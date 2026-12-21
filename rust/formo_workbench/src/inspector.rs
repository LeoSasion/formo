use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde_json::json;

use super::{Action, Panel, Tool, Workbench, actions::NameTarget, units::ValueTarget};
use crate::{
    api::{Material, Update},
    chrome::{self, INK, LINE, MUTED, PANEL},
};

const FIELD_EDGE: Color32 = Color32::from_rgb(184, 181, 175);
const SEARCH_PAPER: Color32 = Color32::from_rgb(250, 249, 247);
const SPLITTER: Color32 = Color32::from_rgb(212, 209, 203);

struct GroupDrag(Vec<String>);

fn compact_outliner(ui: &Ui) -> bool {
    ui.available_width() < 340.0
}

fn short_outliner(ui: &Ui) -> bool {
    ui.ctx().content_rect().height() < 700.0
}

pub(super) fn settings_header(
    ui: &mut Ui,
    title: &str,
    close_label: &str,
    close_icon: Option<egui::Image<'static>>,
    close: &mut bool,
) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), chrome::VIEW_STRIP_HEIGHT - 1.0),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(20.0);
            ui.label(RichText::new(title).font(chrome::medium(17.0)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(10.0);
                if let Some(icon) = close_icon {
                    let response = ui.add(
                        egui::Button::image(icon.alt_text(close_label))
                            .frame_when_inactive(false)
                            .min_size(Vec2::splat(28.0)),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, close_label)
                    });
                    *close |= response.on_hover_text(close_label).clicked();
                }
            });
        },
    );
    ui.separator();
}

fn settings_style(ui: &mut Ui) {
    for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
        ui.style_mut()
            .text_styles
            .insert(role, FontId::proportional(16.0));
    }
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = PANEL;
    inactive.bg_fill = PANEL;
    inactive.bg_stroke = Stroke::NONE;
}

pub(super) fn field_row(ui: &mut Ui, label: &str, field: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let label_width = (ui.available_width() * 0.38).min(122.0);
        let height = 35.0;
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, height),
            egui::Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_size(Vec2::new(label_width, height));
                ui.label(label);
            },
        );
        let size = Vec2::new(ui.available_width(), height);
        let area = ui
            .allocate_ui_with_layout(size, egui::Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(size);
                ui.spacing_mut().interact_size.y = height - 2.0;
                field(ui);
            })
            .response
            .rect;
        ui.painter().hline(
            area.x_range(),
            area.bottom(),
            Stroke::new(1.0_f32, FIELD_EDGE),
        );
    });
}

pub(super) fn settings_section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    ui.separator();
    let state = ui.id().with(title);
    let mut open = ui
        .data(|data| data.get_temp::<bool>(state))
        .unwrap_or(false);
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), 32.0));
    let response = ui.interact(area, state, Sense::click());
    if response.clicked() {
        open = !open;
        ui.data_mut(|data| data.insert_temp(state, open));
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, title)
    });
    chrome::paint_control(ui, &response, area, false);
    ui.painter().text(
        area.left_center(),
        Align2::LEFT_CENTER,
        title,
        chrome::medium(16.0),
        INK,
    );
    chevron(
        ui.painter(),
        area.right_center() - Vec2::new(5.0, 0.0),
        open,
    );
    if open {
        contents(ui);
    }
}

impl Workbench {
    pub(super) fn inspector(&mut self, ctx: &Context) {
        if !self.inspector_visible(ctx)
            && self.tool != Tool::Bevel
            && !self.camera_open
            && self.precise_scale.is_none()
            && !self.solid_tools.is_open()
            && !self.texture_position.open()
            && !self.join_segments.open
        {
            return;
        }
        egui::SidePanel::right("outliner")
            .exact_width(chrome::inspector_width(ctx.content_rect().width()))
            .resizable(false)
            .show_separator_line(false)
            .frame(chrome::strip().fill(PANEL))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let divider =
                    Rect::from_min_max(area.min, egui::pos2(area.left() + 1.0, area.bottom()));
                ui.painter().rect_filled(divider, 0, SPLITTER);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if self.tool == Tool::Bevel {
                    settings_style(ui);
                    self.bevel_panel(ui);
                    return;
                }
                if self.camera_open {
                    settings_style(ui);
                    self.camera_settings_panel(ui);
                    return;
                }
                self.inspector_toolbar(ui);
                #[cfg(not(target_arch = "wasm32"))]
                if self.walkthrough.open() {
                    settings_style(ui);
                    self.walkthrough_panel(ui);
                    return;
                }
                if self.precise_scale.is_some() {
                    settings_style(ui);
                    self.precise_scale_panel(ui);
                    return;
                }
                if self.solid_tools.is_open() {
                    settings_style(ui);
                    self.solid_panel(ui);
                    return;
                }
                if self.texture_position.open() {
                    settings_style(ui);
                    self.texture_position_panel(ui);
                    return;
                }
                if self.join_segments.open {
                    settings_style(ui);
                    self.join_segments_panel(ui);
                    return;
                }
                if matches!(self.panel, Panel::Components | Panel::Styles) {
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 20,
                            right: 16,
                            top: 0,
                            bottom: 12,
                        })
                        .show(ui, |ui| match self.panel {
                            Panel::Styles => self.styles_panel(ui),
                            _ => self.component_library(ui),
                        });
                    return;
                }
                if self.panel == Panel::Scenes && !self.animation_panel_open() {
                    egui::TopBottomPanel::bottom("scene_browser_actions")
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 8)))
                        .show_inside(ui, |ui| self.scene_browser_footer(ui));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.panel == Panel::SolidInspector {
                    egui::TopBottomPanel::bottom("solid_inspector_actions")
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 8)))
                        .show_inside(ui, |ui| self.solid_inspector_footer(ui));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.panel == Panel::Blender {
                    egui::TopBottomPanel::bottom("blender_actions")
                        .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(14, 8)))
                        .show_inside(ui, |ui| self.blender_footer(ui));
                }
                egui::ScrollArea::vertical()
                    .id_salt(("inspector_body", self.panel as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let margin = if self.panel == Panel::Structure {
                            let inset = if compact_outliner(ui) { 15 } else { 20 };
                            egui::Margin {
                                left: inset + 1,
                                right: inset,
                                top: 0,
                                bottom: 12,
                            }
                        } else {
                            egui::Margin {
                                left: 20,
                                right: 16,
                                top: 0,
                                bottom: 12,
                            }
                        };
                        egui::Frame::new()
                            .inner_margin(margin)
                            .show(ui, |ui| match self.panel {
                                Panel::Structure => {
                                    #[cfg(not(target_arch = "wasm32"))]
                                    if self.is_native() {
                                        self.native_building(ui);
                                    }
                                    let short = short_outliner(ui);
                                    let compact = compact_outliner(ui);
                                    self.outliner(ui);
                                    ui.add_space(if short { 2.0 } else { 10.0 });
                                    self.entity_info(ui);
                                    ui.add_space(if short {
                                        0.0
                                    } else if compact {
                                        4.0
                                    } else {
                                        17.0
                                    });
                                    self.materials(ui);
                                }
                                Panel::Layers => self.layers_panel(ui),
                                Panel::Scenes => self.scene_browser_panel(ui),
                                Panel::Display => self.display_panel(ui),
                                Panel::Styles | Panel::Components => {}
                                Panel::Parts => self.component_parts_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::Blender => self.blender_panel(ui),
                                Panel::Annotations => self.annotations_panel(ui),
                                Panel::Drawing => self.drawing_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::Bim => self.bim_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::Terrain => self.terrain_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::SolidInspector => self.solid_inspector_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::AiAssistant => self.assistant_panel(ui),
                                #[cfg(windows)]
                                Panel::PhotoMatch => self.photo_match_panel(ui),
                            });
                    });
            });
    }

    fn inspector_toolbar(&mut self, ui: &mut Ui) {
        let show_labels = chrome::inspector_labels(
            ui.ctx().content_rect().width(),
            self.imports.navigation.sidebar_labels,
        );
        let labels = Panel::ALL.map(|panel| {
            let (en, zh) = panel.label();
            self.t(en, zh)
        });
        let (strip, tabs, menu, caption) = chrome::model_tabs(ui, show_labels.then_some(labels));
        let icon_size = if show_labels {
            chrome::SIDEBAR_TAB_ICON
        } else {
            chrome::SIDEBAR_TAB_LARGE_ICON
        };
        for ((panel, rect), label) in Panel::ALL.into_iter().zip(tabs).zip(labels) {
            if chrome::sidebar_tab_with_caption(
                ui,
                rect,
                ui.id().with(("panel tab", panel as u8)),
                self.icons.image(panel.icon(), icon_size),
                label,
                self.panel == panel,
                caption,
            )
            .clicked()
            {
                self.run(ui.ctx(), Action::ShowPanel(panel));
            }
        }
        ui.painter().hline(
            (strip.left() + 1.0)..=strip.right(),
            strip.bottom() - 0.5,
            Stroke::new(1.0_f32, LINE),
        );
        let options = self.t("Panel Options", "面板选项");
        let response = chrome::sidebar_tab(
            ui,
            menu,
            ui.id().with("panel options"),
            self.icons.image("panel_options", chrome::SIDEBAR_TAB_ICON),
            options,
            !Panel::ALL.contains(&self.panel),
            None,
        );
        chrome::menu(&response)
            .anchor(egui::pos2(strip.right() - 5.0, strip.bottom()))
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                let height = ui.ctx().content_rect().bottom() - strip.bottom() - 24.0;
                egui::ScrollArea::vertical()
                    .max_height(chrome::menu_list_height(height))
                    .show(ui, |ui| self.inspector_options(ui));
            });
    }

    fn inspector_options(&mut self, ui: &mut Ui) {
        if self.panel == Panel::Structure {
            self.menu_item(ui, Action::FindObject);
            if let [id] = self.selected.as_slice()
                && let Some(group) = self
                    .objects
                    .iter()
                    .find(|o| o.id == *id && o.kind == "group")
            {
                let detail = format!("{}    {}", self.t("Layer", "图层"), group.layer);
                ui.add(egui::Label::new(RichText::new(&detail).color(MUTED)).truncate())
                    .on_hover_text(detail);
                self.opening_property(ui);
            }
            for action in [
                Action::Rename,
                Action::AssignLayer,
                Action::Hide,
                Action::Show,
            ] {
                if self.enabled(action, ui.ctx()) {
                    self.menu_item(ui, action);
                }
            }
            self.menu_item(ui, Action::Delete);
            self.menu_item(ui, Action::MaterialLibrary);
        }
        if self.panel == Panel::Scenes && ui.button(self.t("Scene Animation", "场景动画")).clicked()
        {
            self.toggle_animation_panel();
            ui.close();
        }
        self.menu_item(ui, Action::ShowPanel(Panel::Components));
        self.menu_item(ui, Action::ShowPanel(Panel::Parts));
        #[cfg(not(target_arch = "wasm32"))]
        self.menu_item(ui, Action::ShowPanel(Panel::Blender));
        self.menu_item(ui, Action::StyleLibrary);
        self.menu_item(ui, Action::ShowPanel(Panel::Annotations));
        self.menu_item(ui, Action::ShowPanel(Panel::Drawing));
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.menu_item(ui, Action::ShowPanel(Panel::Bim));
            self.menu_item(ui, Action::ShowPanel(Panel::Terrain));
            self.menu_item(ui, Action::ShowPanel(Panel::SolidInspector));
            self.menu_item(ui, Action::ShowPanel(Panel::AiAssistant));
        }
        #[cfg(windows)]
        self.menu_item(ui, Action::ShowPanel(Panel::PhotoMatch));
        self.menu_item(ui, Action::TogglePanel);
    }

    pub(super) fn row_icon(
        &self,
        ui: &mut Ui,
        rect: Rect,
        icon: &str,
        label: &str,
        enabled: bool,
    ) -> egui::Response {
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(
                    rect,
                    ui.id().with((icon, rect.left() as i32)),
                    Sense::click(),
                )
            })
            .inner;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        chrome::paint_control(ui, &response, rect, false);
        if let Some(image) = self.icons.image(icon, 18.0) {
            image
                .tint(if enabled {
                    Color32::WHITE
                } else {
                    Color32::from_white_alpha(100)
                })
                .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(18.0)));
        }
        response.on_hover_text(label)
    }

    pub(super) fn panel_heading(&self, ui: &mut Ui, label: &str) {
        ui.add_space(10.0);
        ui.label(RichText::new(label).font(chrome::medium(19.0)));
        ui.add_space(9.0);
    }

    fn layers_panel(&mut self, ui: &mut Ui) {
        self.panel_heading(ui, self.t("Layers", "图层"));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let hint = self.t("Filter layers…", "筛选图层…");
            ui.add_sized(
                [ui.available_width() - 41.0, 29.0],
                egui::TextEdit::singleline(&mut self.layer_search)
                    .hint_text(hint)
                    .background_color(SEARCH_PAPER),
            );
            let action = Action::NewLayer;
            if self
                .icon_button(
                    ui,
                    "plus",
                    action.label(self),
                    self.enabled(action, ui.ctx()),
                )
                .clicked()
            {
                self.run(ui.ctx(), action);
            }
        });
        ui.add_space(7.0);
        let search = self.layer_search.trim().to_lowercase();
        for layer in self
            .layers
            .clone()
            .into_iter()
            .filter(|ly| ly.name.to_lowercase().contains(&search))
        {
            ui.push_id(&layer.name, |ui| {
                let current = self.active_layer == layer.name;
                let selected = self
                    .layer_focus
                    .as_ref()
                    .map_or(current, |name| *name == layer.name);
                let (row, rect) = panel_row(ui, &layer.name, selected, 84.0);
                let icon = Rect::from_center_size(
                    rect.left_center() + Vec2::new(15.0, 0.0),
                    Vec2::splat(17.0),
                );
                if let Some(image) = self.icons.image("tree_cube", 17.0) {
                    image.paint_at(ui, icon);
                }
                row_text(ui, row.rect, &layer.name, 28.0, INK);
                if !selected {
                    ui.painter().hline(
                        (rect.left() + 28.0)..=rect.right(),
                        rect.bottom() - 0.5,
                        Stroke::new(1.0_f32, LINE),
                    );
                }
                let visible = if layer.visible {
                    self.t("Hide Layer", "隐藏图层")
                } else {
                    self.t("Show Layer", "显示图层")
                };
                if self
                    .row_icon(
                        ui,
                        row_control(rect, 2),
                        if layer.visible {
                            "tree-eye"
                        } else {
                            "tree-inherited_eye_off"
                        },
                        visible,
                        !self.busy,
                    )
                    .clicked()
                {
                    self.layer_focus = Some(layer.name.clone());
                    self.edit(
                        ui.ctx(),
                        json!({"op":"layer_visible", "layer":layer.name, "visible":!layer.visible}),
                    );
                }
                let lock = if layer.locked {
                    self.t("Unlock Layer", "解锁图层")
                } else {
                    self.t("Lock Layer", "锁定图层")
                };
                if self
                    .row_icon(
                        ui,
                        row_control(rect, 1),
                        if layer.locked {
                            "tree-lock"
                        } else {
                            "tree-lock_open"
                        },
                        lock,
                        !self.busy,
                    )
                    .clicked()
                {
                    self.layer_focus = Some(layer.name.clone());
                    self.edit(
                        ui.ctx(),
                        json!({"op":"layer_lock", "layer":layer.name, "locked":!layer.locked}),
                    );
                }
                let options = self.row_icon(
                    ui,
                    row_control(rect, 0),
                    "panel_options",
                    self.t("Layer Actions", "图层操作"),
                    !self.busy,
                );
                if row.clicked() {
                    self.layer_focus = Some(layer.name.clone());
                }
                let mut menu = |ui: &mut Ui| {
                    if ui
                        .add_enabled(
                            !current,
                            egui::Button::new(self.t("Set Current Layer", "设为当前图层")),
                        )
                        .clicked()
                    {
                        self.layer_focus = Some(layer.name.clone());
                        self.edit(ui.ctx(), json!({"op":"layer_active", "layer":layer.name}));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            !self.selected.is_empty(),
                            egui::Button::new(self.t("Move Selection Here", "将选区移入此图层")),
                        )
                        .clicked()
                    {
                        self.layer_focus = Some(layer.name.clone());
                        self.edit(
                            ui.ctx(),
                            json!({"op":"object_layer", "ids":self.selected, "layer":layer.name}),
                        );
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            layer.name != "Layer 0",
                            egui::Button::new(self.t("Rename…", "重命名…")),
                        )
                        .clicked()
                    {
                        self.name_dialog(NameTarget::Layer(layer.name.clone()), layer.name.clone());
                        ui.close();
                    }
                };
                chrome::menu(&options).show(&mut menu);
                chrome::context_menu(&row).show(menu);
            });
        }
        if self.layers.is_empty()
            || !self
                .layers
                .iter()
                .any(|ly| ly.name.to_lowercase().contains(&search))
        {
            ui.label(RichText::new(self.t("No matching layers.", "没有匹配的图层。")).color(MUTED));
        }
        self.layer_properties(ui);
    }

    fn layer_properties(&mut self, ui: &mut Ui) {
        let name = self.layer_focus.as_ref().unwrap_or(&self.active_layer);
        let Some(layer) = self
            .layers
            .iter()
            .find(|layer| &layer.name == name)
            .cloned()
        else {
            return;
        };
        let Some([r, g, b, a]) = layer.rgba else {
            return;
        };
        if !section_heading(
            ui,
            Section::Layer,
            self.t("Layer properties", "图层属性"),
            None,
        )
        .0
        {
            return;
        }
        let before = ((u16::from(a) * 100 + 127) / 255) as u8;
        let mut opacity = before;
        let mut rgb = [r, g, b];
        let mut change = false;
        let mut automatic = false;
        field_row(ui, self.t("Color", "颜色"), |ui| {
            ui.add_enabled_ui(!self.busy, |ui| {
                change = chrome::color_edit(
                    ui,
                    &mut rgb,
                    Some(&mut opacity),
                    self.t("Layer color", "图层颜色"),
                    self.chinese,
                )
                .changed();
                if layer.custom_color {
                    automatic = ui.small_button(self.t("Auto", "自动")).clicked();
                }
            });
        });
        field(
            ui,
            self.t("Opacity", "不透明度"),
            &format!("{opacity}%"),
            None,
            false,
        );
        if automatic {
            self.edit(
                ui.ctx(),
                json!({"op":"layer_color", "layer":layer.name, "rgba":null}),
            );
        } else if change && (rgb != [r, g, b] || opacity != before || !layer.custom_color) {
            self.edit(
                ui.ctx(),
                json!({"op":"layer_color", "layer":layer.name,
                "rgba":[rgb[0],rgb[1],rgb[2],(u16::from(opacity)*255+50)/100]}),
            );
        }
        self.layer_drafting(ui, &layer);
    }

    fn display_panel(&mut self, ui: &mut Ui) {
        self.panel_heading(ui, self.t("Display", "显示"));
        self.appearance_panel(ui);
    }

    fn outliner(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let compact = compact_outliner(ui);
        let row_height = if short_outliner(ui) {
            29.0
        } else if compact {
            32.0
        } else {
            35.0
        };
        let text_size = if compact { 16.0 } else { 17.0 };
        if !self.edit_path.is_empty() {
            let path = self.edit_path.join("  /  ");
            let exit = self.t("Up one level", "返回上一级");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(exit).frame_when_inactive(false),
                    )
                    .clicked()
                {
                    self.edit_group(ui.ctx(), None);
                }
                ui.add(egui::Label::new(path.clone()).truncate())
                    .on_hover_text(path);
            });
        }
        let (_, title) = ui.allocate_space(egui::vec2(width, if compact { 44.0 } else { 48.0 }));
        ui.painter().text(
            title.left_center(),
            Align2::LEFT_CENTER,
            self.t("Outliner", "模型结构"),
            chrome::medium(if compact { 18.0 } else { 20.0 }),
            INK,
        );
        let selected = self.selected.len() + self.hidden_selection.len();
        if selected > 0 {
            ui.painter().text(
                title.right_center(),
                Align2::RIGHT_CENTER,
                if self.chinese {
                    format!("已选 {selected} 项")
                } else {
                    format!("{selected} selected")
                },
                FontId::proportional(14.0),
                MUTED,
            );
        }

        let hint = self.t("Search objects…", "搜索对象…");
        let search_response = ui
            .scope(|ui| {
                let widgets = &mut ui.visuals_mut().widgets;
                for style in [
                    &mut widgets.inactive,
                    &mut widgets.hovered,
                    &mut widgets.active,
                ] {
                    style.bg_stroke = Stroke::new(1.0_f32, FIELD_EDGE);
                    style.corner_radius = 2.into();
                }
                ui.add_sized(
                    [width, 32.0],
                    egui::TextEdit::singleline(&mut self.search)
                        .min_size(egui::vec2(width, 32.0))
                        .hint_text(RichText::new(hint).color(MUTED))
                        .font(FontId::proportional(15.0))
                        .background_color(SEARCH_PAPER)
                        .margin(egui::Margin {
                            left: 35,
                            right: 6,
                            top: 4,
                            bottom: 4,
                        })
                        .desired_width(width),
                )
            })
            .inner;
        if std::mem::take(&mut self.focus_outliner) {
            search_response.request_focus();
            search_response.scroll_to_me(Some(Align::TOP));
        }
        if let Some(icon) = self.icons.image("search", 16.0) {
            let center = search_response.rect.left_center() + Vec2::new(15.0, 0.0);
            icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(16.0)));
        }
        if self.document_name.is_empty() {
            return;
        }

        let root_state = ui.id().with("document_expanded");
        let mut expanded = ui
            .data(|data| data.get_temp::<bool>(root_state))
            .unwrap_or(true);
        ui.add_space(if compact { 4.0 } else { 5.0 });
        let (_, root_rect) = ui.allocate_space(egui::vec2(width, row_height));
        let root = ui.interact(root_rect, ui.id().with("document_root"), Sense::click());
        if root.clicked() {
            expanded = !expanded;
            ui.data_mut(|data| data.insert_temp(root_state, expanded));
        }
        root.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::CollapsingHeader,
                true,
                expanded,
                &self.document_name,
            )
        });
        chrome::paint_control(ui, &root, root.rect, false);
        self.group_drop(ui, &root, root_rect, None, &self.document_name.clone());
        let painter = ui.painter();
        let disclosure = if expanded {
            [
                egui::vec2(-4.0, -2.0),
                egui::vec2(4.0, -2.0),
                egui::vec2(0.0, 2.0),
            ]
        } else {
            [
                egui::vec2(-2.0, -4.0),
                egui::vec2(2.0, 0.0),
                egui::vec2(-2.0, 4.0),
            ]
        };
        let center = root.rect.left_center() + Vec2::new(6.0, 1.0);
        painter.add(egui::Shape::convex_polygon(
            disclosure.map(|point| center + point).to_vec(),
            MUTED,
            Stroke::NONE,
        ));
        if let Some(icon) = self.icons.image("tree-document", 18.0) {
            let center = root.rect.left_center() + Vec2::new(32.0, 0.0);
            icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
        }
        row_label(
            ui,
            root.rect,
            &self.document_name,
            46.0,
            chrome::medium(text_size),
            INK,
        );
        root.on_hover_text(&self.document_name);
        if !expanded && self.search.trim().is_empty() {
            return;
        }
        let search = self.search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("object_rows")
            .max_height(217.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut matched = false;
                let mut rows = Vec::new();
                if !self.outliner_groups.is_empty() {
                    let context_groups: std::collections::HashMap<_, _> = self
                        .objects
                        .iter()
                        .filter(|object| object.kind == "group")
                        .map(|object| (object.id.as_str(), object.editable))
                        .collect();
                    rows.extend(self.outliner_groups.iter().map(|group| {
                        let in_context = context_groups.get(group.id.as_str());
                        (
                            group.id.clone(),
                            group.name.clone(),
                            group.depth,
                            group.hidden,
                            group.locked,
                            in_context.copied().unwrap_or(false),
                            true,
                            in_context.is_some(),
                        )
                    }));
                }
                rows.extend(
                    self.objects
                        .iter()
                        .filter(|object| object.kind != "group" || self.outliner_groups.is_empty())
                        .map(|object| {
                            (
                                object.id.clone(),
                                object.name.clone(),
                                object.depth,
                                object.hidden,
                                object.locked,
                                object.editable,
                                object.kind == "group",
                                true,
                            )
                        }),
                );
                for (id, name, depth, hidden, locked, editable, group, in_context) in rows {
                    if !search.is_empty() && !name.to_lowercase().contains(&search) {
                        continue;
                    }
                    matched = true;
                    ui.push_id(&id, |ui| {
                        let selected = self.selected.contains(&id)
                            || self.hidden_selection.contains(&id)
                            || self.focused_object.as_ref() == Some(&id);
                        let draggable = group && !self.is_native() && !locked && !self.busy;
                        let (_, line) =
                            ui.allocate_space(egui::vec2(ui.available_width(), row_height));
                        let indent = 22.0 + depth.min(7) as f32 * 12.0;
                        let rect = line.with_min_x(line.left() + indent);
                        let row = row_response(
                            ui,
                            rect,
                            &name,
                            selected,
                            if locked { 63.0 } else { 35.0 },
                            draggable,
                        );
                        if group {
                            if draggable && row.drag_started() {
                                let ids = if self.selected.contains(&id)
                                    || self.hidden_selection.contains(&id)
                                {
                                    self.selected
                                        .iter()
                                        .chain(&self.hidden_selection)
                                        .filter(|id| {
                                            self.outliner_groups
                                                .iter()
                                                .any(|group| &group.id == *id && !group.locked)
                                        })
                                        .cloned()
                                        .collect()
                                } else {
                                    vec![id.clone()]
                                };
                                egui::DragAndDrop::set_payload(ui.ctx(), GroupDrag(ids));
                            }
                            self.group_drop(ui, &row, rect, Some(&id), &name);
                        }
                        let center = row.rect.left_center() + egui::vec2(21.0, 0.0);
                        if let Some(icon) = self.icons.image("tree_cube", 18.0) {
                            icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
                        }
                        row_label(
                            ui,
                            row.rect,
                            &name,
                            38.0,
                            FontId::proportional(text_size),
                            if editable || (group && !hidden && !locked) {
                                INK
                            } else {
                                MUTED
                            },
                        );
                        let controls = rect.with_max_x(rect.right() - 7.0);
                        if self
                            .row_icon(
                                ui,
                                row_control(controls, 0),
                                if hidden {
                                    "tree-inherited_eye_off"
                                } else {
                                    "tree-eye"
                                },
                                if hidden {
                                    self.t("Show Object", "显示对象")
                                } else {
                                    self.t("Hide Object", "隐藏对象")
                                },
                                !self.busy && (editable || (hidden && in_context)),
                            )
                            .clicked()
                        {
                            let ids = if selected {
                                let mut ids: Vec<_> = self
                                    .selected
                                    .iter()
                                    .chain(&self.hidden_selection)
                                    .cloned()
                                    .collect();
                                if !ids.contains(&id) {
                                    ids.push(id.clone());
                                }
                                ids
                            } else {
                                vec![id.clone()]
                            };
                            let show = self
                                .objects
                                .iter()
                                .any(|object| object.hidden && ids.contains(&object.id));
                            self.set_outliner_visibility(ui.ctx(), &ids, show);
                        }
                        if locked
                            && self
                                .row_icon(
                                    ui,
                                    row_control(controls, 1),
                                    "tree-lock",
                                    self.t("Unlock Group", "解锁组"),
                                    !self.busy && in_context,
                                )
                                .clicked()
                        {
                            self.edit(ui.ctx(), json!({"op":"object_unlock", "id":id}));
                        }
                        if row.clicked() || row.secondary_clicked() {
                            let modifiers = ui.input(|input| input.modifiers);
                            if editable {
                                if row.clicked() {
                                    let group = (!modifiers.shift && !modifiers.ctrl)
                                        .then_some(id.as_str());
                                    if self.busy || !self.double_click_group(ui.ctx(), group) {
                                        self.select_outliner_row(&id, modifiers, false);
                                    }
                                } else if !self.selected.contains(&id) {
                                    self.select([id.clone()], egui::Modifiers::NONE);
                                }
                            } else if hidden && in_context {
                                if row.clicked() || !self.hidden_selection.contains(&id) {
                                    self.select_outliner_row(&id, modifiers, true);
                                }
                            } else if self.is_native() && group && !in_context {
                                self.select([], egui::Modifiers::NONE);
                                self.error = Some(self.t(
                                    "This is a nested object. Select the top-level group to edit it.",
                                    "这是组内子件。请先选择顶层组，再整体编辑或解组。"
                                ).into());
                            } else if group
                                && !in_context
                                && !locked
                                && !hidden
                                && row.clicked()
                                && !self.busy
                            {
                                self.command(
                                    ui.ctx(),
                                    json!({"op":"outliner_pick_group", "id":id}),
                                    Update::OutlinerPicked,
                                );
                            } else {
                                self.select([], egui::Modifiers::NONE);
                                self.focused_object = Some(id.clone());
                            }
                        }
                        chrome::context_menu(&row.on_hover_text(&name)).show(|ui| {
                            if self.is_native() && self.enabled(Action::MakeGroup, ui.ctx()) {
                                self.menu_item(ui, Action::MakeGroup);
                            }
                            for action in [
                                Action::EnterGroup,
                                Action::Rename,
                                Action::RenameSelection,
                                Action::EditSolidText,
                                Action::MakeComponent,
                                Action::MakeUnique,
                                Action::ReplaceComponent,
                                Action::SplitComponent,
                                Action::AssignLayer,
                                Action::Hide,
                                Action::Show,
                                Action::Lock,
                                Action::Unlock,
                                Action::Explode,
                                Action::Delete,
                            ] {
                                if self.enabled(action, ui.ctx()) {
                                    self.menu_item(ui, action);
                                }
                            }
                            self.selection_menu(ui, true);
                        });
                    });
                }
                matched |= self.outliner_section_boxes(ui, &search);
                if !matched && !search.is_empty() {
                    ui.label(
                        RichText::new(self.t("No matching objects.", "没有匹配的对象。"))
                            .color(MUTED),
                    );
                }
            });
    }

    pub(super) fn select_outliner_row(&mut self, id: &str, modifiers: egui::Modifiers, hidden: bool) {
        if modifiers.ctrl {
            if self.selected.iter().any(|selected| selected == id) {
                self.select([id.to_owned()], egui::Modifiers::SHIFT);
                return;
            }
            if let Some(index) = self
                .hidden_selection
                .iter()
                .position(|selected| selected == id)
            {
                self.hidden_selection.remove(index);
                return;
            }
        }
        if hidden {
            self.select([], modifiers);
            if !self.hidden_selection.iter().any(|selected| selected == id) {
                self.hidden_selection.push(id.to_owned());
            }
        } else {
            self.select([id.to_owned()], modifiers);
        }
    }

    fn set_outliner_visibility(&mut self, ctx: &Context, ids: &[String], visible: bool) {
        let op = if visible {
            "object_show"
        } else {
            "object_hide"
        };
        self.edit(ctx, json!({"op":op, "ids":ids}));
    }

    fn group_drop(
        &mut self,
        ui: &Ui,
        row: &egui::Response,
        rect: Rect,
        target: Option<&str>,
        name: &str,
    ) {
        let Some(drag) = row.dnd_hover_payload::<GroupDrag>() else {
            return;
        };
        if self.busy || !self.can_drop_groups(&drag.0, target) {
            return;
        }
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, INK),
            egui::StrokeKind::Inside,
        );
        egui::Tooltip::for_enabled(row).at_pointer().show(|ui| {
            ui.label(format!("{} {name}", self.t("Move into", "移入")));
        });
        if row.dnd_release_payload::<GroupDrag>().is_some() {
            self.edit(
                ui.ctx(),
                json!({"op":"group_reparent", "ids":drag.0, "parent":target}),
            );
        }
    }

    fn can_drop_groups(&self, ids: &[String], target: Option<&str>) -> bool {
        let find = |id: &str| self.outliner_groups.iter().find(|group| group.id == id);
        let mut ancestor = target;
        while let Some(id) = ancestor {
            let Some(group) = find(id) else { return false };
            if group.hidden
                || group.locked
                || group.component
                || self
                    .layers
                    .iter()
                    .any(|layer| layer.name == group.layer && (!layer.visible || layer.locked))
                || ids.iter().any(|source| source == id)
            {
                return false;
            }
            ancestor = group.parent.as_deref();
        }
        ids.iter()
            .any(|id| find(id).is_some_and(|group| group.parent.as_deref() != target))
    }

    fn entity_info(&mut self, ui: &mut Ui) {
        let ids: Vec<_> = self
            .selected
            .iter()
            .chain(&self.hidden_selection)
            .cloned()
            .collect();
        let objects: Vec<_> = ids
            .iter()
            .filter_map(|id| self.objects.iter().find(|object| object.id == *id))
            .collect();
        let curve = self.has_curve_properties();
        let count = if curve {
            Some(self.t("1 curve selected", "已选中 1 条曲线").to_owned())
        } else {
            (ids.len() > 1).then(|| {
                let all_groups = objects.len() == ids.len()
                    && objects.iter().all(|object| object.kind == "group");
                format!(
                    "{} {}",
                    ids.len(),
                    if all_groups {
                        self.t("groups", "个组")
                    } else {
                        self.t("items selected", "项已选中")
                    }
                )
            })
        };
        let prefer_palette = (compact_outliner(ui) || short_outliner(ui))
            && !self.materials.is_empty()
            && !curve
            && self.tool != Tool::Move
            && (ids.is_empty() || matches!(objects.as_slice(), [object] if object.kind == "group"));
        if !section_heading(
            ui,
            Section::Entity { prefer_palette },
            self.t("Entity info", "实体信息"),
            count.as_deref(),
        )
        .0
        {
            return;
        }
        if curve {
            self.curve_properties(ui);
            return;
        }
        if count.is_some() {
            if objects.len() == ids.len() {
                ui.scope(|ui| {
                    settings_style(ui);
                    self.selection_properties(ui, &ids);
                });
            }
            if self.enabled(Action::RenameSelection, ui.ctx()) {
                self.menu_item(ui, Action::RenameSelection);
            }
            self.opening_property(ui);
            if self.tool == Tool::Move {
                self.move_fields(ui);
            }
            return;
        }
        let selected = ids
            .last()
            .or(self.focused_object.as_ref())
            .and_then(|id| self.objects.iter().find(|o| o.id == *id));
        let Some(object) = selected else {
            if let Some(group) = self
                .focused_object
                .as_ref()
                .and_then(|id| self.outliner_groups.iter().find(|group| group.id == *id))
            {
                field(ui, self.t("Name", "名称"), &group.name, None, false);
                field(ui, self.t("Layer", "图层"), &group.layer, None, false);
                field(
                    ui,
                    self.t("Material", "材质"),
                    group
                        .material
                        .as_deref()
                        .unwrap_or(self.t("Default", "默认")),
                    None,
                    false,
                );
                return;
            }
            ui.label(
                RichText::new(if self.selected.is_empty() {
                    self.t("Nothing selected", "未选择任何对象")
                } else {
                    self.t("Edge", "边")
                })
                .color(MUTED),
            );
            return;
        };
        let id = object.id.clone();
        let editable = object.editable || object.hidden;
        let opening_in_menu = object.kind == "group" && !object.hidden && self.selected.len() == 1;
        ui.add_space(4.0);
        field(ui, self.t("Name", "名称"), &object.name, None, false);
        if let Some([lo, hi]) = object.bounds {
            for (axis, label) in [
                self.t("Width", "宽度"),
                self.t("Depth", "深度"),
                self.t("Height", "高度"),
            ]
            .into_iter()
            .enumerate()
            {
                let value = self.units.length(hi[axis] - lo[axis]);
                field(ui, label, &value, None, false);
            }
        }
        if editable {
            self.selection_properties(ui, &[id]);
        } else {
            field(ui, self.t("Layer", "图层"), &object.layer, None, false);
        }
        if !opening_in_menu {
            self.opening_property(ui);
        }
        if self.tool == Tool::Move {
            self.move_fields(ui);
        }
    }

    fn selection_properties(&mut self, ui: &mut Ui, ids: &[String]) {
        let mut objects = ids
            .iter()
            .filter_map(|id| self.objects.iter().find(|object| object.id == *id));
        let Some(first) = objects.next() else { return };
        let mut layer = Some(first.layer.clone());
        let mut material = Some(first.material.clone());
        let mut visible = Some(!first.hidden);
        let mut writable = first.editable;
        for object in objects {
            if object.layer != first.layer {
                layer = None;
            }
            if object.material != first.material {
                material = None;
            }
            if object.hidden != first.hidden {
                visible = None;
            }
            writable &= object.editable;
        }
        let mixed = self.t("Multiple values", "多个值");
        // A single visible group keeps its layer and visibility controls in the
        // tree and panel menus. Show mixed values inline for a multiple selection.
        let summary = ids.len() == 1 && first.kind == "group" && !first.hidden;
        let previous_layer = layer.clone();
        if !summary {
            field_row(ui, self.t("Layer", "图层"), |ui| {
                ui.add_enabled_ui(writable && !self.busy, |ui| {
                    chrome::combo_box("selection_layer")
                        .width(ui.available_width())
                        .selected_text(layer.as_deref().unwrap_or(mixed))
                        .show_ui(ui, |ui| {
                            for choice in &self.layers {
                                chrome::combo_option(
                                    ui,
                                    &mut layer,
                                    Some(choice.name.clone()),
                                    &choice.name,
                                );
                            }
                        });
                });
            });
        }
        let previous_material = material.clone();
        let label = self.t("Material", "材质");
        let name = match &material {
            Some(Some(name)) => name.as_str(),
            Some(None) => self.t("Default", "默认"),
            None => mixed,
        };
        let paint = material
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|name| self.materials.iter().find(|m| m.name == *name));
        let enabled = writable && !self.busy && !self.materials.is_empty();
        let response = field(ui, label, name, paint, enabled);
        if enabled {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::ComboBox,
                    true,
                    format!("{label} {name}"),
                )
            });
            chrome::menu(&response).show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height(chrome::menu_list_height(220.0))
                    .show(ui, |ui| {
                        for choice in &self.materials {
                            if chrome::combo_option(
                                ui,
                                &mut material,
                                Some(Some(choice.name.clone())),
                                &choice.name,
                            )
                            .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            });
        }
        let previous_visibility = visible;
        if !summary {
            let visibility = |value| {
                if value {
                    self.t("Show", "显示")
                } else {
                    self.t("Hide", "隐藏")
                }
            };
            field_row(ui, self.t("Visibility", "可见性"), |ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    chrome::combo_box("selection_visible")
                        .width(ui.available_width())
                        .selected_text(visible.map(visibility).unwrap_or(mixed))
                        .show_ui(ui, |ui| {
                            chrome::combo_option(ui, &mut visible, Some(true), visibility(true));
                            if writable {
                                chrome::combo_option(
                                    ui,
                                    &mut visible,
                                    Some(false),
                                    visibility(false),
                                );
                            }
                        });
                });
            });
        }
        if layer != previous_layer {
            self.edit(
                ui.ctx(),
                json!({"op":"object_layer", "ids":ids, "layer":layer}),
            );
        } else if material != previous_material
            && let Some(Some(name)) = material
        {
            self.edit(
                ui.ctx(),
                json!({"op":"apply_material", "ids":ids, "material":name}),
            );
        } else if visible != previous_visibility
            && let Some(visible) = visible
        {
            self.set_outliner_visibility(ui.ctx(), ids, visible);
        }
    }

    fn move_fields(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        let zero = self.units.length(0.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (axis, value) in ["X", "Y", "Z"].into_iter().zip(&mut self.units.move_input) {
                ui.label(axis);
                ui.add_enabled(
                    !self.busy,
                    egui::TextEdit::singleline(value)
                        .desired_width(67.0)
                        .hint_text(&zero),
                );
            }
        });
        ui.add_space(4.0);
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(self.t("Apply move", "应用移动")),
            )
            .clicked()
        {
            let values = self.units.move_input.clone();
            let values = values.each_ref().map(|text| {
                if text.trim().is_empty() {
                    "0"
                } else {
                    text.as_str()
                }
            });
            self.parse_measurements(
                ui.ctx(),
                ValueTarget::MoveFields,
                "length",
                String::new(),
                &values,
            );
        }
    }

    fn materials(&mut self, ui: &mut Ui) {
        let (expanded, heading) =
            section_heading(ui, Section::Materials, self.t("Materials", "材质"), None);
        let action = Action::MaterialLibrary;
        if self
            .row_icon(
                ui,
                heading.with_min_x(heading.right() - 32.0),
                "panel_options",
                action.label(self),
                self.enabled(action, ui.ctx()),
            )
            .clicked()
        {
            self.run(ui.ctx(), action);
        }
        if !expanded {
            return;
        }
        let active_material = if self.tool == Tool::Paint {
            self.paint_material.as_deref()
        } else {
            let mut objects = self
                .selected
                .iter()
                .chain(&self.hidden_selection)
                .map(|id| {
                    self.objects
                        .iter()
                        .find(|object| object.id == *id)
                        .and_then(|object| object.material.as_deref())
                });
            objects
                .next()
                .flatten()
                .filter(|name| objects.all(|other| other == Some(*name)))
        }
        .map(str::to_owned);
        let mut chosen = None;
        if self.materials.is_empty() {
            ui.label(RichText::new(self.t("No document materials", "文档没有材质")).color(MUTED));
            self.menu_item(ui, Action::MaterialLibrary);
            return;
        }
        let gap = if short_outliner(ui) {
            2.0
        } else if compact_outliner(ui) {
            6.0
        } else {
            10.0
        };
        ui.add_space(gap);
        let cell_width = (ui.available_width() / 4.0).max(60.0);
        egui::ScrollArea::horizontal()
            .id_salt("material_palette")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for material in self.materials.clone() {
                        let active = active_material.as_ref() == Some(&material.name);
                        let image = material
                            .texture
                            .as_deref()
                            .and_then(|id| self.material_image(ui.ctx(), id));
                        if swatch(
                            ui,
                            &material,
                            image.as_ref(),
                            active,
                            self.session.is_some() && !self.busy,
                            cell_width,
                        ) {
                            chosen = Some(material.name.clone());
                        }
                    }
                });
            });
        if let Some(material) = chosen {
            self.set_tool(Tool::Paint);
            self.paint_material = Some(material);
        }
    }
}

fn panel_row(ui: &mut Ui, label: &str, selected: bool, controls: f32) -> (egui::Response, Rect) {
    collection_row(ui, label, selected, controls, false)
}

pub(super) fn collection_row(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    controls: f32,
    draggable: bool,
) -> (egui::Response, Rect) {
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 35.0));
    (
        row_response(ui, rect, label, selected, controls, draggable),
        rect,
    )
}

fn row_response(
    ui: &mut Ui,
    rect: Rect,
    label: &str,
    selected: bool,
    controls: f32,
    draggable: bool,
) -> egui::Response {
    let response = ui.interact(
        rect.with_max_x(rect.right() - controls),
        ui.id().with("row"),
        if draggable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    chrome::paint_control(ui, &response, rect, selected);
    if response.gained_focus() && !ui.clip_rect().contains_rect(rect) {
        response.scroll_to_me(None);
    }
    response
}

pub(super) fn row_control(rect: Rect, index: usize) -> Rect {
    Rect::from_center_size(
        rect.right_center() - Vec2::new(14.0 + index as f32 * 28.0, 0.0),
        egui::vec2(28.0, 30.0),
    )
}

pub(super) fn row_text(ui: &Ui, rect: Rect, label: &str, offset: f32, color: Color32) {
    row_label(ui, rect, label, offset, FontId::proportional(16.0), color);
}

fn row_label(ui: &Ui, rect: Rect, label: &str, offset: f32, font: FontId, color: Color32) {
    let start = rect.left_center() + Vec2::new(offset, 0.0);
    let mut job = egui::text::LayoutJob::simple(
        label.to_owned(),
        font,
        color,
        (rect.right() - start.x - 3.0).max(0.0),
    );
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    ui.painter().with_clip_rect(rect).galley(
        start - Vec2::Y * (galley.size().y * 0.5),
        galley,
        color,
    );
}

fn field(
    ui: &mut Ui,
    label: &str,
    value: &str,
    paint: Option<&Material>,
    dropdown: bool,
) -> egui::Response {
    let compact = compact_outliner(ui);
    let font = FontId::proportional(if compact { 16.0 } else { 17.0 });
    let (id, row) = ui.allocate_space(egui::vec2(ui.available_width(), 41.0));
    let start = row.left() + (row.width() * 0.39).round();
    let area = row.with_min_x(start);
    let response = ui.interact(
        area,
        id,
        if dropdown {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    if dropdown {
        chrome::paint_control(ui, &response, area, false);
        let anchor = area.right_center() - Vec2::new(13.0, 0.0);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                anchor + egui::vec2(-4.0, -2.0),
                anchor + egui::vec2(4.0, -2.0),
                anchor + egui::vec2(0.0, 3.0),
            ],
            INK,
            Stroke::NONE,
        ));
    }
    let painter = ui.painter();
    let anchor = egui::pos2(start + 7.0, row.center().y);
    painter.text(
        egui::pos2(row.left() + 6.0, anchor.y),
        Align2::LEFT_CENTER,
        label,
        font.clone(),
        INK,
    );
    let icon_offset = if let Some(material) = paint {
        painter.rect_filled(
            Rect::from_center_size(anchor + Vec2::new(8.0, 0.0), Vec2::splat(16.0)),
            0,
            material_color(material),
        );
        24.0
    } else {
        0.0
    };
    let text_area = if dropdown {
        area.with_max_x(area.right() - 23.0)
    } else {
        area
    };
    row_label(ui, text_area, value, 7.0 + icon_offset, font, INK);
    painter.hline(
        start..=row.right(),
        row.bottom() - 0.5,
        Stroke::new(1.0_f32, FIELD_EDGE),
    );
    response.on_hover_text(value)
}

fn material_color(material: &Material) -> Color32 {
    let [r, g, b, a] = material.color;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn swatch(
    ui: &mut Ui,
    material: &Material,
    image: Option<&egui::TextureHandle>,
    active: bool,
    enabled: bool,
    width: f32,
) -> bool {
    let font_size = if width < 80.0 { 14.0 } else { 17.0 };
    let caption =
        ui.painter()
            .layout_no_wrap(material.name.clone(), FontId::proportional(font_size), INK);
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .frame(false)
            .min_size(Vec2::new(width, 94.0)),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, active, &material.name)
    });
    let tile = Rect::from_center_size(
        egui::pos2(response.rect.center().x, response.rect.top() + 28.0),
        Vec2::splat(56.0),
    );
    let painter = ui.painter();
    let [r, g, b, a] = material.color;
    if image.is_some() {
        super::materials::draw_texture_swatch(ui, tile, material.color, image);
    } else if a < 255 {
        painter.rect_filled(tile, 0, Color32::WHITE);
        let cell = tile.width() / 7.0;
        for y in 0..7 {
            for x in ((y + 1) % 2..7).step_by(2) {
                let origin = tile.min + Vec2::new(x as f32, y as f32) * cell;
                painter.rect_filled(
                    Rect::from_min_size(origin, Vec2::splat(cell)),
                    0,
                    Color32::from_gray(190),
                );
            }
        }
        painter.rect_filled(tile, 0, material_color(material));
        painter.add(egui::Shape::convex_polygon(
            vec![tile.left_bottom(), tile.right_top(), tile.right_bottom()],
            Color32::from_rgb(r, g, b),
            Stroke::NONE,
        ));
        painter.line_segment(
            [tile.left_bottom(), tile.right_top()],
            Stroke::new(1.0_f32, MUTED),
        );
    } else {
        painter.rect_filled(tile, 0, Color32::from_rgb(r, g, b));
    }
    painter.rect_stroke(
        tile,
        0,
        Stroke::new(1.0_f32, MUTED),
        egui::StrokeKind::Inside,
    );
    let anchor = egui::pos2(response.rect.center().x, tile.bottom() + 22.5);
    let label_rect = Rect::from_center_size(
        anchor,
        Vec2::new((caption.size().x + 12.0).min(width), 29.0),
    );
    painter.add(chrome::horizontal_control_background(
        &response, label_rect, active,
    ));
    painter
        .with_clip_rect(label_rect)
        .galley(anchor - caption.size() / 2.0, caption, INK);
    response.on_hover_text(&material.name).clicked()
}

#[derive(Clone, Copy, Hash)]
enum Section {
    Layer,
    Entity { prefer_palette: bool },
    Materials,
}

fn section_heading(
    ui: &mut Ui,
    section: Section,
    title: &str,
    detail: Option<&str>,
) -> (bool, Rect) {
    let state = ui.id().with(section);
    let mut expanded = ui
        .data(|data| data.get_temp::<bool>(state))
        .unwrap_or(!matches!(
            section,
            Section::Entity {
                prefer_palette: true
            }
        ));
    let height = if short_outliner(ui) { 40.0 } else { 42.0 };
    let compact = compact_outliner(ui);
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), height));
    let toggle = if matches!(section, Section::Materials) {
        area.with_max_x(area.right() - 32.0)
    } else {
        area
    };
    let response = ui.interact(toggle, state, Sense::click());
    if response.clicked() {
        expanded = !expanded;
        ui.data_mut(|data| data.insert_temp(state, expanded));
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, expanded, title)
    });
    chrome::paint_control(ui, &response, toggle, false);
    chevron(
        ui.painter(),
        area.left_center() + Vec2::new(9.0, 0.0),
        expanded,
    );
    ui.painter().text(
        area.left_center() + Vec2::new(26.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        chrome::medium(if compact { 18.0 } else { 20.0 }),
        INK,
    );
    if let Some(detail) = detail {
        ui.painter().text(
            area.right_center() - Vec2::new(3.0, 0.0),
            Align2::RIGHT_CENTER,
            detail,
            FontId::proportional(if compact { 14.0 } else { 15.0 }),
            MUTED,
        );
    }
    (expanded, area)
}

pub(super) fn chevron(painter: &egui::Painter, center: egui::Pos2, expanded: bool) {
    let points = if expanded {
        [
            egui::vec2(-4.0, -2.0),
            egui::vec2(0.0, 2.0),
            egui::vec2(4.0, -2.0),
        ]
    } else {
        [
            egui::vec2(-2.0, -4.0),
            egui::vec2(2.0, 0.0),
            egui::vec2(-2.0, 4.0),
        ]
    };
    painter.add(egui::Shape::line(
        points.map(|point| center + point).to_vec(),
        Stroke::new(1.1_f32, INK),
    ));
}
