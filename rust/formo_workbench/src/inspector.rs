use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde_json::json;

use super::{Action, Panel, Tool, Workbench, actions::NameTarget, units::ValueTarget};
use crate::{
    api::Material,
    chrome::{self, INK, LINE, MUTED, PANEL},
};

const FIELD_EDGE: Color32 = Color32::from_rgb(184, 181, 175);
const ROW_HOVER: Color32 = Color32::from_rgb(235, 232, 226);
const SEARCH_PAPER: Color32 = Color32::from_rgb(250, 249, 247);
const SPLITTER: Color32 = Color32::from_rgb(212, 209, 203);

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
            ui.label(RichText::new(title).size(17.0).color(INK));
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
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(area, 0, ROW_HOVER);
    }
    ui.painter().text(
        area.left_center(),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(16.0),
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
        if !self.inspector_visible(ctx) && self.tool != Tool::Bevel && !self.camera_open {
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
                egui::ScrollArea::vertical()
                    .id_salt(("inspector_body", self.panel as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 20,
                                right: 16,
                                top: 0,
                                bottom: 12,
                            })
                            .show(ui, |ui| match self.panel {
                                Panel::Structure => {
                                    self.outliner(ui);
                                    ui.add_space(10.0);
                                    self.entity_info(ui);
                                    ui.add_space(12.0);
                                    self.materials(ui);
                                }
                                Panel::Layers => self.layers_panel(ui),
                                Panel::Scenes => self.scenes_panel(ui),
                                Panel::Display => self.display_panel(ui),
                                Panel::Styles | Panel::Components => {}
                                Panel::Annotations => self.annotations_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::Bim => self.bim_panel(ui),
                                #[cfg(not(target_arch = "wasm32"))]
                                Panel::Terrain => self.terrain_panel(ui),
                                #[cfg(windows)]
                                Panel::PhotoMatch => self.photo_match_panel(ui),
                            });
                    });
            });
    }

    fn inspector_toolbar(&mut self, ui: &mut Ui) {
        let (_, strip) =
            ui.allocate_space(Vec2::new(ui.available_width(), chrome::VIEW_STRIP_HEIGHT));
        let start = strip.left() + 5.0;
        let options_width = 30.0;
        let with_icons = strip.width() >= 343.0 || self.chinese;
        let width = (strip.right() - start - options_width) / 4.0;
        for (index, panel) in Panel::ALL.into_iter().enumerate() {
            let left = start + index as f32 * width;
            let rect =
                Rect::from_min_size(egui::pos2(left, strip.top() + 5.0), egui::vec2(width, 36.0));
            let (en, zh) = panel.label();
            let label = self.t(en, zh);
            let response = ui.interact(rect, ui.id().with(("panel tab", index)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    self.panel == panel,
                    label,
                )
            });
            if self.panel == panel {
                chrome::accent(ui.painter(), rect);
            } else if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(rect, 0, ROW_HOVER);
            }
            let galley =
                ui.painter()
                    .layout_no_wrap(label.to_owned(), FontId::proportional(14.0), INK);
            let mut x = (rect.width() - galley.size().x) * 0.5;
            if with_icons && let Some(icon) = self.icons.image(panel.icon(), 17.0) {
                x -= 10.5;
                icon.paint_at(
                    ui,
                    Rect::from_center_size(
                        egui::pos2(rect.left() + x + 8.5, rect.center().y),
                        Vec2::splat(17.0),
                    ),
                );
                x += 21.0;
            }
            ui.painter().with_clip_rect(rect).galley(
                egui::pos2(rect.left() + x, rect.center().y - galley.size().y * 0.5),
                galley,
                INK,
            );
            if response.clicked() {
                self.run(ui.ctx(), Action::ShowPanel(panel));
            }
        }
        ui.painter().hline(
            (strip.left() + 1.0)..=strip.right(),
            strip.bottom() - 0.5,
            Stroke::new(1.0_f32, LINE),
        );
        let menu = Rect::from_center_size(
            egui::pos2(strip.right() - options_width / 2.0, strip.center().y),
            Vec2::splat(27.0),
        );
        let options = self.t("Panel Options", "面板选项");
        let response = self.row_icon(ui, menu, "panel_options", options, true);
        if !Panel::ALL.contains(&self.panel) {
            let painter = ui.painter();
            chrome::accent(painter, menu);
            painter.text(
                menu.center(),
                Align2::CENTER_CENTER,
                "…",
                FontId::proportional(15.0),
                INK,
            );
        }
        chrome::menu(&response).show(|ui| {
            if self.panel == Panel::Structure {
                self.menu_item(ui, Action::FindObject);
                self.menu_item(ui, Action::Delete);
                self.menu_item(ui, Action::MaterialLibrary);
            }
            if self.panel == Panel::Scenes
                && ui.button(self.t("Scene Animation", "场景动画")).clicked()
            {
                self.toggle_animation_panel();
                ui.close();
            }
            self.menu_item(ui, Action::ShowPanel(Panel::Components));
            self.menu_item(ui, Action::StyleLibrary);
            self.menu_item(ui, Action::ShowPanel(Panel::Annotations));
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.menu_item(ui, Action::ShowPanel(Panel::Bim));
                self.menu_item(ui, Action::ShowPanel(Panel::Terrain));
            }
            #[cfg(windows)]
            self.menu_item(ui, Action::ShowPanel(Panel::PhotoMatch));
            self.menu_item(ui, Action::TogglePanel);
        });
    }

    fn row_icon(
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
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 2, ROW_HOVER);
        }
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

    fn panel_heading(&self, ui: &mut Ui, label: &str) {
        ui.add_space(10.0);
        ui.label(RichText::new(label).font(FontId::new(19.0, chrome::heading_family())));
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
    }

    fn scenes_panel(&mut self, ui: &mut Ui) {
        if self.animation_panel_open() {
            self.animation_panel(ui);
            return;
        }
        self.panel_heading(ui, self.t("Scenes", "场景"));
        let current = self.current_view.clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let action = Action::NewScene;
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
            let update = self.t("Update Active Scene", "更新当前场景");
            if self
                .icon_button(ui, "refresh", update, current.is_some() && !self.busy)
                .clicked()
                && let Some(id) = &current
            {
                self.edit(
                    ui.ctx(),
                    json!({"op":"scene_update", "id":id, "camera":self.viewport.camera_pose()}),
                );
            }
            if self
                .icon_button(ui, "present", self.t("Scene Animation", "场景动画"), true)
                .clicked()
            {
                self.toggle_animation_panel();
            }
        });
        ui.add_space(7.0);
        let count = self.views.len();
        if count == 0 {
            ui.label(RichText::new(self.t("No saved scenes.", "没有已保存的场景。")).color(MUTED));
        }
        for (index, view) in self.views.clone().into_iter().enumerate() {
            ui.push_id(&view.id, |ui| {
                let (row, rect) = panel_row(ui, &view.name, current.as_ref() == Some(&view.id), 28.0);
                let center = rect.left_center() + Vec2::new(15.0, 0.0);
                if let Some(image) = self.icons.image("tree-scene", 18.0) {
                    image.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
                }
                row_text(ui, row.rect, &view.name, 29.0, INK);
                let options = self.row_icon(ui, row_control(rect, 0), "panel_options", self.t("Scene Actions", "场景操作"), !self.busy);
                if !self.busy && row.clicked() { self.show_scene(ui.ctx(), &view.id); }
                let mut menu = |ui: &mut Ui| {
                    if ui.button(self.t("Update from Current View", "从当前视图更新")).clicked() {
                        self.edit(ui.ctx(), json!({"op":"scene_update", "id":view.id, "camera":self.viewport.camera_pose()}));
                        ui.close();
                    }
                    if ui.button(self.t("Rename…", "重命名…")).clicked() {
                        self.name_dialog(NameTarget::Scene(view.id.clone()), view.name.clone());
                        ui.close();
                    }
                    for (enabled, next, label) in [
                        (index > 0, index.saturating_sub(1), self.t("Move Up", "上移")),
                        (index + 1 < count, index + 1, self.t("Move Down", "下移")),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            self.edit(ui.ctx(), json!({"op":"scene_move", "id":view.id, "index":next}));
                            ui.close();
                        }
                    }
                    if ui.button(self.t("Delete Scene", "删除场景")).clicked() {
                        self.edit(ui.ctx(), json!({"op":"scene_delete", "id":view.id}));
                        ui.close();
                    }
                };
                chrome::menu(&options).show(&mut menu);
                chrome::context_menu(&row).show(menu);
            });
        }
    }

    fn display_panel(&mut self, ui: &mut Ui) {
        self.panel_heading(ui, self.t("Display", "显示"));
        self.appearance_panel(ui);
    }

    fn outliner(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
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
        let (_, title) =
            ui.allocate_space(egui::vec2(width, if self.chinese { 41.0 } else { 36.0 }));
        ui.painter().text(
            title.left_center() - Vec2::new(0.0, 3.0),
            Align2::LEFT_CENTER,
            self.t("Outliner", "模型结构"),
            FontId::new(19.0, chrome::heading_family()),
            INK,
        );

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
                    style.corner_radius = 4.into();
                }
                ui.add_sized(
                    [width, 29.0],
                    egui::TextEdit::singleline(&mut self.search)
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
        let (_, root_rect) = ui.allocate_space(egui::vec2(width, 35.0));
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
        let painter = ui.painter();
        if root.hovered() || root.has_focus() {
            painter.rect_filled(root.rect, 0, ROW_HOVER);
        }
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
        painter.with_clip_rect(root.rect).text(
            root.rect.left_center() + Vec2::new(46.0, 0.0),
            Align2::LEFT_CENTER,
            &self.document_name,
            FontId::new(18.0, chrome::heading_family()),
            INK,
        );
        if !expanded && self.search.trim().is_empty() {
            return;
        }
        let search = self.search.trim().to_lowercase();
        egui::ScrollArea::vertical()
            .id_salt("object_rows")
            .max_height(217.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for index in 0..self.objects.len() {
                    let object = &self.objects[index];
                    if !object.name.to_lowercase().contains(&search) {
                        continue;
                    }
                    let (id, name) = (object.id.clone(), object.name.clone());
                    let (depth, hidden, locked, editable) =
                        (object.depth, object.hidden, object.locked, object.editable);
                    ui.push_id(&id, |ui| {
                        let selected = self.selected.contains(&id)
                            || self.focused_object.as_ref() == Some(&id);
                        let (row, rect) =
                            panel_row(ui, &name, selected, if locked { 56.0 } else { 28.0 });
                        let offset = 26.0 + depth.min(7) as f32 * 12.0;
                        let center = row.rect.left_center() + egui::vec2(offset, 0.0);
                        if let Some(icon) = self.icons.image("tree_cube", 18.0) {
                            icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
                        }
                        row_text(
                            ui,
                            row.rect,
                            &name,
                            offset + 16.0,
                            if editable { INK } else { MUTED },
                        );
                        if self
                            .row_icon(
                                ui,
                                row_control(rect, 0),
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
                                !self.busy && (editable || hidden),
                            )
                            .clicked()
                        {
                            let op = if hidden { "object_show" } else { "object_hide" };
                            self.edit(ui.ctx(), json!({"op":op, "id":id}));
                        }
                        if locked
                            && self
                                .row_icon(
                                    ui,
                                    row_control(rect, 1),
                                    "tree-lock",
                                    self.t("Unlock Group", "解锁组"),
                                    !self.busy,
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
                                        self.select([id.clone()], modifiers);
                                    }
                                } else if !self.selected.contains(&id) {
                                    self.select([id.clone()], egui::Modifiers::NONE);
                                }
                            } else {
                                self.select([], egui::Modifiers::NONE);
                                self.focused_object = Some(id.clone());
                            }
                        }
                        chrome::context_menu(&row.on_hover_text(&name)).show(|ui| {
                            for action in [
                                Action::EnterGroup,
                                Action::Rename,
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
                        });
                    });
                }
            });
    }

    fn entity_info(&mut self, ui: &mut Ui) {
        if !section_heading(ui, self.t("Entity info", "实体信息"), self.chinese) {
            return;
        }
        if self.selected.len() > 1 {
            ui.label(format!(
                "{} {}",
                self.selected.len(),
                self.t("items selected", "项已选中")
            ));
            if self.tool == Tool::Move {
                self.move_fields(ui);
            }
            return;
        }
        let selected = self
            .selected
            .last()
            .or(self.focused_object.as_ref())
            .and_then(|id| self.objects.iter().find(|o| o.id == *id));
        let Some(object) = selected else {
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
        ui.add_space(3.0);
        field(ui, self.t("Name", "名称"), &object.name, None, self.chinese);
        field(
            ui,
            self.t("Layer", "图层"),
            &object.layer,
            None,
            self.chinese,
        );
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
                field(ui, label, &value, None, self.chinese);
            }
        }
        let paint = self
            .materials
            .iter()
            .find(|material| Some(material.name.as_str()) == object.material.as_deref());
        field(
            ui,
            self.t("Material", "材料"),
            object
                .material
                .as_deref()
                .unwrap_or(self.t("Default", "默认")),
            paint,
            self.chinese,
        );
        ui.horizontal(|ui| {
            for action in [Action::Rename, Action::AssignLayer] {
                if self.enabled(action, ui.ctx()) {
                    self.menu_item(ui, action);
                }
            }
        });
        if self.tool == Tool::Move {
            self.move_fields(ui);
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
        if !section_heading(ui, self.t("Materials", "材料"), self.chinese) {
            return;
        }
        let active_material = if self.tool == Tool::Paint {
            self.paint_material.as_deref()
        } else {
            self.selected
                .last()
                .and_then(|id| self.objects.iter().find(|object| object.id == *id))
                .and_then(|object| object.material.as_deref())
        }
        .map(str::to_owned);
        let mut chosen = None;
        if self.materials.is_empty() {
            ui.label(RichText::new(self.t("No document materials", "文档没有材质")).color(MUTED));
            self.menu_item(ui, Action::MaterialLibrary);
            return;
        }
        ui.add_space(if self.chinese { 15.0 } else { 19.0 });
        let compact_width = (ui.available_width() < 340.0).then(|| {
            ((ui.available_width() - 23.0) / 4.0)
                .floor()
                .clamp(60.0, 71.0)
        });
        egui::ScrollArea::horizontal()
            .id_salt("material_palette")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x =
                        if compact_width.is_some() { 4.0 } else { 6.0 };
                    ui.add_space(11.0);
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
                            compact_width,
                        ) {
                            chosen = Some(material.name.clone());
                        }
                    }
                    let action = Action::MaterialLibrary;
                    if self
                        .icon_button(
                            ui,
                            "panel_options",
                            action.label(self),
                            self.enabled(action, ui.ctx()),
                        )
                        .clicked()
                    {
                        self.run(ui.ctx(), action);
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
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 35.0));
    let response = ui.interact(
        rect.with_max_x(rect.right() - controls),
        ui.id().with(("row", rect.top() as i32)),
        Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    if selected {
        chrome::accent(ui.painter(), rect);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 0, ROW_HOVER);
    }
    (response, rect)
}

fn row_control(rect: Rect, index: usize) -> Rect {
    Rect::from_center_size(
        rect.right_center() - Vec2::new(14.0 + index as f32 * 28.0, 0.0),
        egui::vec2(28.0, 30.0),
    )
}

fn row_text(ui: &Ui, rect: Rect, label: &str, offset: f32, color: Color32) {
    ui.painter().with_clip_rect(rect).text(
        rect.left_center() + Vec2::new(offset, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(16.0),
        color,
    );
}

fn field(ui: &mut Ui, label: &str, value: &str, paint: Option<&Material>, chinese: bool) {
    let (_, row) = ui.allocate_space(egui::vec2(
        ui.available_width(),
        if chinese { 39.0 } else { 38.0 },
    ));
    let painter = ui.painter();
    let start = row.left() + 146.0;
    let anchor = egui::pos2(start + 9.0, row.center().y + 3.0);
    painter.text(
        egui::pos2(row.left() + 12.0, anchor.y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(18.0),
        INK,
    );
    let value_clip = Rect::from_min_max(egui::pos2(start, row.top()), row.max);
    let value_painter = painter.with_clip_rect(value_clip);
    let icon_offset = if let Some(material) = paint {
        value_painter.rect_filled(
            Rect::from_center_size(anchor + Vec2::new(8.0, 0.0), Vec2::splat(16.0)),
            0,
            material_color(material),
        );
        19.0
    } else {
        0.0
    };
    value_painter.text(
        anchor + Vec2::new(icon_offset, 0.0),
        Align2::LEFT_CENTER,
        value,
        FontId::proportional(18.0),
        INK,
    );
    painter.hline(
        start..=row.right(),
        row.bottom() - 0.5,
        Stroke::new(1.0_f32, FIELD_EDGE),
    );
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
    compact_width: Option<f32>,
) -> bool {
    let font_size = if compact_width.is_some() { 14.0 } else { 18.0 };
    let caption =
        ui.painter()
            .layout_no_wrap(material.name.clone(), FontId::proportional(font_size), INK);
    let width = compact_width.unwrap_or_else(|| (caption.size().x + 20.0).clamp(71.0, 92.0));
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
    let anchor = egui::pos2(response.rect.center().x, tile.bottom() + 17.0);
    let label_rect = Rect::from_center_size(
        anchor,
        Vec2::new((caption.size().x + 12.0).min(width), 23.0),
    );
    if active {
        chrome::accent(painter, label_rect);
    } else if response.hovered() || response.has_focus() {
        painter.rect_filled(label_rect, 0, ROW_HOVER);
    }
    painter
        .with_clip_rect(label_rect)
        .galley(anchor - caption.size() / 2.0, caption, INK);
    response.on_hover_text(&material.name).clicked()
}

fn section_heading(ui: &mut Ui, title: &str, chinese: bool) -> bool {
    let state = ui.id().with(title);
    let mut expanded = ui.data(|data| data.get_temp::<bool>(state)).unwrap_or(true);
    let height = if chinese { 42.0 } else { 38.0 };
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), height));
    let response = ui.interact(area, state, Sense::click());
    if response.clicked() {
        expanded = !expanded;
        ui.data_mut(|data| data.insert_temp(state, expanded));
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, expanded, title)
    });
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(area, 0, ROW_HOVER);
    }
    chevron(
        ui.painter(),
        area.left_center() + Vec2::new(13.0, 0.0),
        expanded,
    );
    ui.painter().text(
        area.left_center() + Vec2::new(29.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(21.0, chrome::heading_family()),
        INK,
    );
    expanded
}

fn chevron(painter: &egui::Painter, center: egui::Pos2, expanded: bool) {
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
