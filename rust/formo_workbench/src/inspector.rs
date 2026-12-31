use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde_json::json;

use super::layer_filter::{LayerFilter, LayerQuery, LayerState};
use super::{Action, Panel, Tool, Workbench, actions::NameTarget, units::ValueTarget};
use crate::{
    api::{Material, Update},
    chrome,
};


#[path = "inspector/layer_folders.rs"]
mod layer_folders;
#[cfg(not(target_arch = "wasm32"))]
#[path = "inspector/layer_legend.rs"]
mod layer_legend;
#[cfg(not(target_arch = "wasm32"))]
#[path = "inspector/layer_pens.rs"]
mod layer_pens;
#[cfg(not(target_arch = "wasm32"))]
#[path = "inspector/layer_transparency.rs"]
mod layer_transparency;

// The pointer and its modifiers can both change again before the frame ends.
fn tree_primary(input: &egui::InputState, pressed: bool) -> (egui::Modifiers, Option<egui::Pos2>) {
    input
        .events
        .iter()
        .rev()
        .find_map(|event| match event {
            egui::Event::PointerButton {
                button: egui::PointerButton::Primary,
                pressed: down,
                pos,
                modifiers,
            } if *down == pressed => Some((*modifiers, Some(*pos))),
            _ => None,
        })
        .unwrap_or((input.modifiers, None))
}

#[derive(Default)]
pub(super) struct LayerRows {
    folders: layer_folders::FolderRows,
    // Model membership never participates in row selection or batch actions.
    marked: std::collections::HashSet<String>,
    assignment: Option<(String, super::actions::RowTargets)>,
    #[cfg(not(target_arch = "wasm32"))]
    keyboard_row: Option<egui::Id>,
    #[cfg(not(target_arch = "wasm32"))]
    rename_click: Option<egui::Id>,
    pub(super) names: std::collections::BTreeSet<String>,
    focus: Option<String>,
    anchor: Option<String>,
}

impl LayerRows {
    pub(super) fn rename(&mut self, old: &str, new: &str) {
        if self.names.remove(old) {
            self.names.insert(new.to_owned());
        }
        for value in [&mut self.anchor, &mut self.focus] {
            if value.as_deref() == Some(old) {
                *value = Some(new.to_owned());
            }
        }
    }

    pub(super) fn retain(&mut self, layers: &[crate::api::Layer]) {
        if !self.names.is_empty() || self.anchor.is_some() {
            let valid: std::collections::HashSet<_> = layers.iter().map(|l| &l.name).collect();
            self.names.retain(|n| valid.contains(n));
            self.anchor = self.anchor.take().filter(|n| valid.contains(n));
        }
        if self.focus.as_ref().is_some_and(|n| !self.names.contains(n)) {
            self.focus = self.names.first().cloned();
        }
    }

    // Undo may remove the anchor without removing other selected rows.
    fn uses_drawing_layer(&self) -> bool {
        self.names.is_empty() && self.folders.selected.is_empty()
            && self.anchor.is_none() && self.folders.anchor.is_none()
    }

    fn single(&mut self, name: &str) {
        self.folders.clear_selection();
        self.names.clear();
        self.names.insert(name.to_owned());
        self.anchor = Some(name.to_owned());
        self.focus = self.anchor.clone();
    }

    pub(super) fn pick(&mut self, name: &str, rows: &[&str], toggle: bool, range: bool) {
        if range
            && let Some(anchor) = self.anchor.as_deref()
            && let Some(a) = rows.iter().position(|&s| s == anchor)
            && let Some(b) = rows.iter().position(|&s| s == name)
        {
            if !toggle {
                self.names.clear();
            }
            self.names
                .extend(rows[a.min(b)..=a.max(b)].iter().map(|s| (*s).to_owned()));
            self.focus = Some(name.to_owned());
        } else if toggle {
            self.anchor = Some(name.to_owned());
            if self.names.remove(name) {
                if self.focus.as_deref() == Some(name) {
                    self.focus = self.names.first().cloned();
                }
            } else {
                self.names.insert(name.to_owned());
                self.focus = self.anchor.clone();
            }
        } else {
            self.single(name);
        }
    }
}

// The document owns visibility and undo. Remember just the starting mask for
// Exit Isolation. A different layer list or a manual visibility change ends it.
#[derive(Default)]
pub(super) struct LayerIsolation {
    original: Vec<bool>,
    pub(super) active: bool,
    pub(super) pending: Option<Vec<bool>>,
    states: std::collections::BTreeSet<u64>,
}

impl LayerIsolation {
    pub(super) fn refresh(
        &mut self,
        before: &[crate::api::Layer],
        after: &[crate::api::Layer],
        previous: u64,
        state: u64,
        update: Update,
        replaced: bool,
    ) {
        if self.original.is_empty() {
            return;
        }
        if replaced
            || matches!(update, Update::SceneShown)
            || !before
                .iter()
                .map(|l| &l.name)
                .eq(after.iter().map(|l| &l.name))
        {
            *self = Self::default();
            return;
        }
        let current: Vec<_> = after.iter().map(|l| l.visible).collect();
        let requested = self.pending.take();
        if before.iter().map(|l| l.visible).eq(current.iter().copied()) {
            return;
        }
        // Only recognize history states actually visited during isolation.
        // A matching pattern of hidden layers alone does not prove provenance.
        if self.active {
            self.states.insert(previous);
        }
        if requested.as_ref() == Some(&current) {
            self.active = current != self.original;
            if self.active {
                self.states.insert(state);
            }
        } else if matches!(update, Update::OutlinerHistory) {
            self.active = self.states.contains(&state);
        } else {
            *self = Self::default();
        }
        while self.states.len() > 512 {
            self.states.pop_first();
        }
    }
}

impl Workbench {
    pub(super) fn isolate_layer_rows(&mut self, ctx: &Context, target: Option<&str>) {
        if !self.is_native() || self.busy || !self.edit_path.is_empty() {
            return;
        }
        let next: Vec<bool> = if let Some(name) = target {
            // Isolation can also be invoked independently of the panel. Never
            // use a cached row list after an edit or a model selection change.
            let rows = if self.filtering_layers() {
                let search = self.layer_search.clone();
                let rows = self.layer_tree_rows(&search);
                if !rows.iter().any(|r| r.layer.is_some() && r.name == name) {
                    return;
                }
                rows
            } else {
                Vec::new()
            };
            let selected = self.layer_rows.names.contains(name)
                .then(|| self.selected_layer_tree_names(&rows));
            let keep = |n: &str| selected.as_ref().map_or(n == name, |set| set.contains(n));
            if !self
                .layers
                .iter()
                .any(|l| l.name != formo_api::DEFAULT_LAYER && keep(&l.name))
            {
                return;
            }
            self.layers
                .iter()
                .map(|l| l.name == formo_api::DEFAULT_LAYER || keep(&l.name))
                .collect()
        } else if self.layer_isolation.active {
            self.layer_isolation.original.clone()
        } else {
            return;
        };
        self.switch_layers(ctx, LayerSwitch::Isolate(next));
    }

    fn switch_layers(&mut self, ctx: &Context, switch: LayerSwitch) {
        #[cfg(target_arch = "wasm32")]
        let _ = ctx;
        if self.busy || !self.is_native() || !self.edit_path.is_empty() {
            return;
        }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        for (index, l) in self.layers.iter().enumerate() {
            let (visible, locked) = match &switch {
                LayerSwitch::Isolate(next) => (Some(next[index]), None),
                LayerSwitch::Visible(on) => (Some(*on), None),
                LayerSwitch::Locked(on) => (None, Some(*on)),
                LayerSwitch::Selection(names, visible, locked) => {
                    if !names.contains(&l.name) {
                        continue;
                    }
                    (*visible, *locked)
                }
            };
            if visible.is_some_and(|on| on != l.visible) || locked.is_some_and(|on| on != l.locked)
            {
                request.steps.push(formo_api::Step::SetLayerState {
                    name: l.name.clone(),
                    visible,
                    locked,
                });
            }
        }
        if request.steps.is_empty() {
            return;
        }
        if request.steps.len() > formo_api::MAX_STEPS {
            self.error = Some(
                self.t(
                    "At most 256 layers can change at once.",
                    "一次最多变更 256 个图层。",
                )
                .into(),
            );
            return;
        }
        if let LayerSwitch::Isolate(next) = switch {
            if !self.layer_isolation.active {
                self.layer_isolation = LayerIsolation {
                    original: self.layers.iter().map(|l| l.visible).collect(),
                    ..Default::default()
                };
            }
            self.layer_isolation.pending = Some(next);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.submit_native(
            ctx,
            request,
            Update::Edited {
                select_result: false,
                line: false,
            },
        );
    }
}

enum LayerSwitch {
    Isolate(Vec<bool>),
    Visible(bool),
    Locked(bool),
    Selection(std::collections::BTreeSet<String>, Option<bool>, Option<bool>),
}

struct GroupDrag {
    ids: Vec<String>,
    session: Option<String>,
    revision: Option<String>,
}

// The tree highlights one row per owner. A picked face and its edges
// still count separately, even if all of them belong to one tree row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct InspectorSelection {
    items: usize,
    objects: usize,
}

impl InspectorSelection {
    fn label(self, chinese: bool, show_objects: bool) -> String {
        let mut text = if chinese {
            format!("已选 {} 项", self.items)
        } else {
            format!("{} selected", self.items)
        };
        if show_objects && self.objects > 0 && self.items > self.objects {
            let n = self.objects;
            if chinese {
                text.push_str(&format!(" · 涉及 {n} 个对象"));
            } else {
                let unit = if n == 1 { "object" } else { "objects" };
                text.push_str(&format!(" · {n} {unit}"));
            }
        }
        text
    }
}

fn compact_outliner(ui: &Ui) -> bool {
    ui.available_width() < 340.0
}

// Use the same text edges in the sidebar header, scrolling body and pinned actions.
pub(super) fn panel_margin(ui: &Ui, vertical: i8) -> egui::Margin {
    let inset = if compact_outliner(ui) { 18 } else { 24 };
    egui::Margin {
        left: inset + 1,
        right: inset,
        top: vertical,
        bottom: vertical,
    }
}

fn short_outliner(ui: &Ui) -> bool {
    ui.ctx().content_rect().height() < 700.0
}

pub(super) fn search_input(
    ui: &mut Ui,
    input: egui::TextEdit<'_>,
    hint: &str,
    size: Vec2,
    icon: Option<egui::Image<'_>>,
) -> egui::Response {
    let colors = chrome::colors(ui);
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for style in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                style.bg_stroke = Stroke::new(1.0_f32, colors.field_edge);
                style.corner_radius = 2.into();
            }
            let input = if icon.is_some() {
                input.margin(egui::Margin {
                    left: 35,
                    right: 6,
                    top: 4,
                    bottom: 4,
                })
            } else {
                input
            };
            ui.add_sized(
                size,
                input
                    .min_size(size)
                    .hint_text(RichText::new(hint).color(colors.muted))
                    .font(FontId::proportional(15.0))
                    .background_color(colors.field)
                    .desired_width(size.x),
            )
        })
        .inner;
    if let Some(icon) = icon
        && let Some(size) = icon.size()
    {
        let center = response.rect.left_center() + Vec2::new(15.0, 0.0);
        icon.paint_at(ui, Rect::from_center_size(center, size));
    }
    response
}

pub(super) fn settings_header(
    ui: &mut Ui,
    title: &str,
    close_label: &str,
    close_icon: Option<egui::Image<'static>>,
    close: &mut bool,
) {
    let margin = panel_margin(ui, 0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), chrome::VIEW_STRIP_HEIGHT - 1.0),
        egui::Layout::left_to_right(Align::Center),
        |ui| {
            ui.add_space(f32::from(margin.left));
            ui.label(RichText::new(title).font(chrome::medium(18.0)).color(chrome::colors(ui).ink));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(f32::from(margin.right) - 6.);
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

pub(super) fn settings_footer(ui: &mut Ui, id: &'static str, contents: impl FnOnce(&mut Ui)) {
    egui::TopBottomPanel::bottom(id)
        .frame(
            egui::Frame::new()
                .fill(chrome::colors(ui).panel)
                .inner_margin(panel_margin(ui, 16)),
        )
        .show_inside(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), contents);
        });
}

pub(super) fn settings_body(ui: &mut Ui, id: &'static str, contents: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(panel_margin(ui, 20))
                .show(ui, contents);
        });
}

// The two library headers already have a panel margin. Let the floating
// scrollbar use that margin instead of covering cards and combo arrows.
pub(super) fn library_body(
    ui: &mut Ui,
    id: impl std::hash::Hash,
    height: f32,
    contents: impl FnOnce(&mut Ui),
) {
    let (_, body) = ui.allocate_space(Vec2::new(ui.available_width(), height.max(0.)));
    let scroll = ui.spacing().scroll;
    let right = (body.right() + scroll.bar_width + scroll.bar_inner_margin)
        .min(ui.clip_rect().right())
        .max(body.right());
    let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(body.with_max_x(right)));
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .min_scrolled_height(0.)
        .show(&mut pane, |ui| {
            ui.set_width(body.width());
            contents(ui);
        });
}

fn settings_style(ui: &mut Ui) {
    for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
        ui.style_mut()
            .text_styles
            .insert(role, FontId::proportional(16.0));
    }
    let colors = chrome::colors(ui);
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = colors.panel;
    inactive.bg_fill = colors.panel;
    inactive.bg_stroke = Stroke::NONE;
}

pub(super) fn field_row(ui: &mut Ui, label: &str, field: impl FnOnce(&mut Ui)) {
    field_row_with_label_width(ui, label, (ui.available_width() * 0.38).min(122.0), field);
}

pub(super) fn field_row_with_label_width(
    ui: &mut Ui,
    label: &str,
    label_width: f32,
    field: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        let height = 38.0;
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
            Stroke::new(1.0_f32, chrome::colors(ui).field_edge),
        );
    });
}

pub(super) fn settings_section(ui: &mut Ui, title: &str, contents: impl FnOnce(&mut Ui)) {
    ui.add_space(6.);
    chrome::section(ui, title, title, false, contents);
}

#[cfg(not(target_arch = "wasm32"))]
struct StyleTargets {
    enabled: bool,
    mixed_opacity: bool,
    mixed_normal: bool,
    mixed_cut: bool,
    binding: egui::Id,
}

#[cfg(not(target_arch = "wasm32"))]
impl StyleTargets {
    // Commit explicitly. Moving to another control discards a pending draft.
    fn number(
        &self,
        ui: &mut Ui,
        name: &str,
        original: String,
        hint: &str,
        width: f32,
    ) -> (egui::Response, Option<String>) {
        let id = self.binding.with(name);
        let draft_id = ui.make_persistent_id(("layer style draft", name));
        let draft = ui
            .data(|d| d.get_temp::<(egui::Id, String)>(draft_id))
            .filter(|(binding, _)| *binding == id && self.enabled);
        let focused =
            draft.is_some() && ui.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id));
        let escape =
            focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let submit = focused && !escape && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if escape {
            ui.memory_mut(|m| m.surrender_focus(id));
        }

        let mut text = draft
            .filter(|_| !escape)
            .map_or_else(|| original.clone(), |(_, v)| v);
        let number = ui.add_enabled(
            self.enabled,
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .char_limit(18)
                .frame(false)
                .desired_width(width)
                .hint_text(hint),
        );

        if number.has_focus() && self.enabled && !escape && !submit {
            ui.data_mut(|d| {
                d.insert_temp(egui::Id::new("formo-draft-field"), id);
                d.insert_temp(draft_id, (id, text));
            });
            (number, None)
        } else {
            ui.data_mut(|d| d.remove::<(egui::Id, String)>(draft_id));

            (number, (submit && text.trim() != original).then_some(text))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Workbench {
    fn layer_style_targets(&self, layer: &crate::api::Layer) -> StyleTargets {
        let rows = &self.layer_rows.names;
        let multi = rows.len() > 1 && rows.contains(&layer.name);
        let mut enabled = self.folder_writable()
            && self.edit_instances.is_none()
            && self.python_console.edit_ids.is_empty()
            && self.dialog.is_none()
            && self.confirm.is_none()
            && !self.document_modal()
            && layer.visible
            && !layer.locked
            && (!rows.contains(&layer.name) || self.layer_rows.folders.selected.is_empty());
        let (mut mixed_opacity, mut mixed_normal, mut mixed_cut) = (false, false, false);
        if multi {
            let mut seen = 0;
            for selected in self.layers.iter().filter(|l| rows.contains(&l.name)) {
                enabled &= selected.visible && !selected.locked;
                mixed_opacity |= selected.opacity != layer.opacity;
                mixed_normal |= selected.drafting.lineweight != layer.drafting.lineweight;
                mixed_cut |= selected.drafting.cut_weight != layer.drafting.cut_weight;
                seen += 1;
            }
            enabled &= seen == rows.len() && seen <= formo_api::MAX_STEPS;
        }
        // A draft or popup belongs to the exact row set that opened it.
        let binding = egui::Id::new((
            "layer style",
            &self.session,
            self.modeling.document_id(),
            self.modeling.revision(),
            &layer.name,
            rows,
            enabled,
        ));
        StyleTargets {
            enabled,
            mixed_opacity,
            mixed_normal,
            mixed_cut,
            binding,
        }
    }

    fn layer_style_menu(&mut self, ui: &mut Ui, layer: &crate::api::Layer) {
        let targets = self.layer_style_targets(layer);
        let current = self
            .layer_rows
            .assignment
            .as_ref()
            .is_some_and(|(name, pick)| name == &layer.name && pick.same_members(self));
        ui.add_enabled_ui(current && targets.enabled, |ui| {
            ui.push_id(targets.binding, |ui| {
                self.layer_transparency_menu(ui, layer, &targets);
                self.layer_pen_menu(ui, layer, &targets);
            });
        });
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
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let divider =
                    Rect::from_min_max(area.min, egui::pos2(area.left() + 1.0, area.bottom()));
                ui.painter().rect_filled(divider, 0, chrome::colors(ui).splitter);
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
                        .inner_margin(panel_margin(ui, 18))
                        .show(ui, |ui| match self.panel {
                            Panel::Styles => self.styles_panel(ui),
                            _ => self.component_library(ui),
                        });
                    return;
                }
                if self.panel == Panel::Scenes && !self.animation_panel_open() {
                    egui::TopBottomPanel::bottom("scene_browser_actions")
                        .frame(egui::Frame::new().inner_margin(panel_margin(ui, 12)))
                        .show_inside(ui, |ui| self.scene_browser_footer(ui));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.panel == Panel::SolidInspector {
                    egui::TopBottomPanel::bottom("solid_inspector_actions")
                        .frame(egui::Frame::new().inner_margin(panel_margin(ui, 12)))
                        .show_inside(ui, |ui| self.solid_inspector_footer(ui));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.panel == Panel::Blender {
                    egui::TopBottomPanel::bottom("blender_actions")
                        .frame(egui::Frame::new().inner_margin(panel_margin(ui, 12)))
                        .show_inside(ui, |ui| self.blender_footer(ui));
                }
                let painting = self.panel == Panel::Structure
                    && self.is_native()
                    && self.tool == Tool::Paint;
                let _body = egui::ScrollArea::vertical()
                    .id_salt(("inspector_body", self.panel as u8, painting))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut margin = panel_margin(ui, 20);
                        margin.top = if self.panel == Panel::Structure { 16 } else { 8 };
                        egui::Frame::new()
                            .inner_margin(margin)
                            .show(ui, |ui| match self.panel {
                                Panel::Structure => {
                                    // The eyedropper must remain in reach even with a
                                    // long outliner. Restore the tree scroll on exit.
                                    if painting {
                                        ui.push_id("brush", |ui| self.materials(ui));
                                        ui.add_space(18.);
                                    }
                                    #[cfg(not(target_arch = "wasm32"))]
                                    if self.is_native() {
                                        self.native_building(ui);
                                    }
                                    let gap = if compact_outliner(ui) || short_outliner(ui) { 16. } else { 22. };
                                    self.outliner(ui);
                                    ui.add_space(gap);
                                    ui.scope(|ui| {
                                        settings_style(ui);
                                        ui.spacing_mut().button_padding.x = 8.;
                                        self.entity_info(ui);
                                    });
                                    if !painting {
                                        ui.add_space(gap);
                                        self.materials(ui);
                                    }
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
                #[cfg(feature = "qa-benchmark")]
                if self.panel == Panel::Structure {
                    let probe = egui::Id::new(("qa-tree-filter-click", &self.session));
                    ui.ctx().data_mut(|d| {
                        if d.get_temp::<String>(probe).is_some() {
                            d.insert_temp(probe.with("body"), _body.state.offset.y);
                        }
                    });
                }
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
            Stroke::new(1.0_f32, chrome::colors(ui).line),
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
        #[cfg(feature = "qa-benchmark")]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-panel-options"), menu.center()));
        chrome::menu(&response)
            .anchor(egui::pos2(strip.right() - 5.0, strip.bottom()))
            .align(egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                // Allow the translated command and its binding to share one row.
                ui.set_width(if self.chinese { 244. } else { 304. });
                // The popup itself must allow the same height as the list.
                let height = chrome::menu_list_height(
                    ui.ctx().content_rect().bottom() - strip.bottom() - 32.,
                );
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .max_height(height)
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
                ui.add(egui::Label::new(RichText::new(&detail).color(chrome::colors(ui).muted)).truncate())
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
        if (!self.is_native() || self.edit_path.is_empty())
            && self.panel == Panel::Scenes
            && ui.button(self.t("Scene Animation", "场景动画")).clicked()
        {
            self.toggle_animation_panel();
            ui.close();
        }
        if matches!(self.panel, Panel::Structure | Panel::Scenes) {
            ui.add_space(10.);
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
        ui.add_space(10.);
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
                let response = ui.interact(
                    rect,
                    ui.id().with((icon, rect.left() as i32)),
                    Sense::click(),
                );
                if ui.is_rect_visible(rect) {
                    chrome::paint_control(ui, &response, rect, false);
                    if let Some(image) = self.icons.image(icon, 18.0) {
                        image.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(18.0)));
                    }
                }
                response
            })
            .inner;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        response.on_hover_text(label)
    }

    pub(super) fn panel_heading(&self, ui: &mut Ui, label: &str) {
        ui.add_space(10.0);
        ui.label(RichText::new(label).font(chrome::medium(20.0)));
        ui.add_space(16.0);
    }

    pub(super) fn edit_layer_rows(&mut self, ctx: &Context, command: serde_json::Value) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && let Some(name) = command["layer"].as_str()
            && self.layer_rows.names.contains(name)
            && self.layer_rows.names.len() > 1
        {
            let mut request = formo_api::Request::new(formo_api::Action::Apply);
            // Only row actions opt into this path. Active layer, object reassignment
            // and resource editors retain their own explicit target.
            if self.layer_rows.names.len() > formo_api::MAX_STEPS {
                self.error = Some(
                    self.t("Select at most 256 layers.", "一次最多选择 256 个图层。")
                        .into(),
                );
                return;
            }
            for layer in self
                .layers
                .iter()
                .filter(|l| self.layer_rows.names.contains(&l.name))
            {
                let mut item = command.clone();
                item["layer"] = json!(layer.name);
                if item["op"] == "layer_opacity"
                    && let Some([r, g, b, _]) = layer.rgba
                {
                    item["fallback_rgb"] = json!([r, g, b]);
                }
                match crate::native::command(&item, &self.objects) {
                    Ok(one) => request.steps.extend(one.steps),
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                }
            }
            self.submit_native(
                ctx,
                request,
                Update::Edited {
                    select_result: false,
                    line: false,
                },
            );
            return;
        }
        self.edit(ctx, command);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn layer_row_key(&mut self, ctx: &Context) -> bool {
        let Some(row) = self.layer_rows.keyboard_row else {
            return false;
        };
        if self.panel != Panel::Layers
            || !self.is_native()
            || !self.inspector_visible(ctx)
            || self.tool != Tool::Select
            || !self.edit_path.is_empty()
            || !ctx.input(|i| i.focused)
            || !ctx.memory(|m| m.has_focus(row))
        {
            self.layer_rows.keyboard_row = None;
            return false;
        }
        if self.layer_rows.names.len() + self.layer_rows.folders.selected.len() != 1
            || !ctx.input_mut(|i| {
                i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::F2)
            })
        {
            return false;
        }
        if let Some(name) = self.layer_rows.folders.selected.first().cloned() {
            self.start_folder_editor(Some(name), None);
        } else if let Some(layer) = self.layers.iter().find(|l| {
            self.layer_rows.names.contains(&l.name)
                && l.name != formo_api::DEFAULT_LAYER
                && l.visible
                && !l.locked
        }) {
            self.rename_layer_dialog(layer.name.clone());
        }
        true
    }

    fn rename_layer_dialog(&mut self, name: String) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.layer_rows.rename_click = None;
        }
        self.name_dialog(NameTarget::Layer(name.clone()), name);
    }

    fn layer_filter_menu(&mut self, ui: &mut Ui, width: f32) -> bool {
        let mut filter = self.layer_filter;
        let title = |state| match state {
            LayerState::All => self.t("All", "全部"),
            LayerState::Visible => self.t("Visible", "可见"),
            LayerState::Hidden => self.t("Hidden", "隐藏"),
            LayerState::Locked => self.t("Locked", "锁定"),
            LayerState::Unprinted => self.t("Unprinted", "不打印"),
            LayerState::Selection => self.t("Selection", "选区"),
            LayerState::Used => self.t("In use", "已使用"),
            LayerState::Unused => self.t("Unused", "未使用"),
        };
        let mut label = title(filter.state).to_owned();
        if filter.inverted {
            label.insert_str(0, "≠ ");
        }
        let mut reset = false;
        let button = chrome::combo_box("layer-filter")
            .width(width)
            .height(chrome::menu_rows_height(6))
            .selected_text(label)
            .show_ui(ui, |ui| {
                // Keep both actions visible even if the popup is height-limited.
                use LayerState::*;
                ui.set_width(if self.chinese { 242. } else { 322. });
                ui.columns(2, |columns| {
                    for pair in [[All, Selection], [Visible, Hidden], [Used, Unused], [Locked, Unprinted]] {
                        for (col, state) in columns.iter_mut().zip(pair) {
                            let option = chrome::combo_option(col, &mut filter.state, state, title(state));
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            layer_folders::qa(col, &format!("qa-layer-filter-{state:?}").to_ascii_lowercase(), &option);
                            if option.clicked() {
                                col.close();
                            }
                        }
                    }
                });
                ui.add_space(10.);
                ui.columns(2, |columns| {
                    let invert = chrome::menu_row(
                        &mut columns[0], self.t("Invert filter", "反向筛选"), "", filter.inverted, true,
                    );
                    layer_folders::qa(&columns[0], "qa-layer-filter-invert", &invert);
                    if invert.clicked() {
                        filter.inverted = !filter.inverted;
                        columns[0].close();
                    }
                    let clear = chrome::menu_row(
                        &mut columns[1], self.t("Reset filters", "清空筛选"), "", false, true,
                    );
                    layer_folders::qa(&columns[1], "qa-layer-filter-reset", &clear);
                    if clear.clicked() {
                        filter = LayerFilter::default();
                        reset = true;
                        columns[1].close();
                    }
                });
            })
            .response;
        layer_folders::qa(ui, "qa-layer-filter", &button);
        button.on_hover_text(self.t(
            "Filter the list without changing model visibility or selection.",
            "仅筛选列表，保留模型可见性和选区。",
        ));
        if reset {
            self.layer_search.clear();
        }
        let changed = reset || self.layer_filter != filter;
        self.layer_filter = filter;
        changed
    }

    fn layer_search_bar(&mut self, ui: &mut Ui, controls: f32) {
        let hint = self.t("Search…", "搜索…");
        let native = self.is_native();
        let filter_width = if self.chinese { 96. } else { 124. };
        let menu = if native {
            filter_width + ui.spacing().item_spacing.x
        } else {
            0.
        };
        let width = (ui.available_width() - controls - menu).max(42.);
        let input = search_input(
            ui,
            egui::TextEdit::singleline(&mut self.layer_search)
                .id(egui::Id::new(("layer-search", &self.session))),
            hint,
            Vec2::new(width, 29.0),
            None,
        );
        layer_folders::qa(ui, "qa-layer-search", &input);
        let changed = input.changed();
        input.on_hover_text(self.t(
            "Search layer and folder names. * matches any text and ? matches one character.",
            "按图层或目录名搜索。* 匹配任意文字，? 匹配一个字符。",
        ));
        if (native && self.layer_filter_menu(ui, filter_width)) || changed {
            self.layer_rows = LayerRows {
                marked: std::mem::take(&mut self.layer_rows.marked),
                folders: self.layer_rows.folders.filtered(),
                ..Default::default()
            };
        }
    }

    fn layers_panel(&mut self, ui: &mut Ui) {
        self.layer_folder_heading(ui);
        let native = self.is_native() && self.edit_path.is_empty();
        // All four actions on the search row leave only 66 points for an English name
        // even at the maximum panel width. Keep search and filter together above them.
        if native {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.;
                self.layer_search_bar(ui, 0.);
            });
            ui.add_space(8.);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if native {
                ui.add_space((ui.available_width() - 158.).max(0.));
                let all_visible = self.layers.iter().all(|l| l.visible);
                let all_locked = self.layers.iter().all(|l| l.locked);
                let enabled = !self.busy && !self.layers.is_empty();
                let eye = self.icon_button(
                    ui,
                    if all_visible {
                        "tree-eye"
                    } else {
                        "tree-inherited_eye_off"
                    },
                    if all_visible {
                        self.t(
                            "Hide all layers, including filtered rows",
                            "隐藏所有图层，含筛选外的行",
                        )
                    } else {
                        self.t(
                            "Show all layers, including filtered rows",
                            "显示所有图层，含筛选外的行",
                        )
                    },
                    enabled,
                );
                let lock = self.icon_button(
                    ui,
                    if all_locked {
                        "tree-lock"
                    } else {
                        "tree-lock_open"
                    },
                    if all_locked {
                        self.t(
                            "Unlock all layers, including filtered rows",
                            "解锁所有图层，含筛选外的行",
                        )
                    } else {
                        self.t(
                            "Lock all layers, including filtered rows",
                            "锁定所有图层，含筛选外的行",
                        )
                    },
                    enabled,
                );
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-layer-all-eye"), eye.rect.center());
                    d.insert_temp(egui::Id::new("qa-layer-all-lock"), lock.rect.center());
                });
                if eye.clicked() {
                    self.switch_layers(ui.ctx(), LayerSwitch::Visible(!all_visible));
                } else if lock.clicked() {
                    self.switch_layers(ui.ctx(), LayerSwitch::Locked(!all_locked));
                }
            } else {
                self.layer_search_bar(ui, 41.);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if native {
                self.layer_order_menu(ui);
            }
            let action = Action::NewLayer;
            let add = self.icon_button(
                ui,
                "plus",
                action.label(self),
                self.enabled(action, ui.ctx()),
            );
            layer_folders::qa(ui, "qa-layer-new", &add);
            if add.clicked() {
                self.run(ui.ctx(), action);
            }
        });
        ui.add_space(12.0);
        self.layer_folder_editor(ui);
        let search = self.layer_search.trim().to_owned();
        let mut reveal = false;
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let marked = self.selection_layer_names();
            // Consume the change even while filtering or scrolling. A later
            // frame must not pull the list back to an unchanged selection.
            reveal = !marked.is_empty()
                && marked != self.layer_rows.marked
                && !self.filtering_layers()
                && self.tool == Tool::Select
                && !self.busy
                && !self.document_modal()
                && !egui::Popup::is_any_open(ui.ctx())
                && ui.input(|i| {
                    i.focused && !i.pointer.any_down() && i.smooth_scroll_delta == Vec2::ZERO
                })
                && !ui
                    .memory(|m| m.focused())
                    .is_some_and(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some());
            self.layer_rows.marked = marked;
        }
        let rows = self.layer_tree_rows(&search);
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            let shown: Vec<_> = rows.iter().map(|r| {
                let kind = if r.layer.is_some() { "layer" } else { "folder" };
                format!("{kind}:{}", r.name)
            }).collect();
            d.insert_temp(egui::Id::new("qa-layer-filter-rows"), shown);
        });
        if self.layer_usage_unavailable() {
            ui.weak(self.t("Updating layer usage…", "正在更新图层用量…"));
            if !self.busy {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
            }
            return;
        }
        let names: Vec<_> = rows.iter().filter(|r| r.layer.is_some()).map(|r| r.name.as_str()).collect();
        for item in &rows {
            let Some(index) = item.layer else {
                self.layer_folder_row(ui, item, &rows, &mut reveal);
                continue;
            };
            let layer = &self.layers[index].clone();
            ui.push_id(&layer.name, |ui| {
                let current = self.active_layer == layer.name;
                let selected = self.layer_rows.names.contains(&layer.name)
                    || (current && self.layer_rows.uses_drawing_layer());
                let native = self.is_native();
                let tree = !self.layer_folders.is_empty();
                let draggable = tree && self.folder_writable() && layer.name != formo_api::DEFAULT_LAYER;
                let (row, rect) = panel_row(ui, &layer.name, selected, native, draggable);
                if tree {
                    self.layer_folder_drag(ui, &row, item, layer.folder.as_deref());
                }
                let marked = native && self.layer_rows.marked.contains(&layer.name);
                let marker = row.rect.right_center() - Vec2::new(8., 0.);
                if marked && reveal {
                    reveal = false;
                    if !ui.clip_rect().contains_rect(row.rect) {
                        row.scroll_to_me(None);
                    }
                }
                let pencil = Rect::from_center_size(
                    rect.left_center() + Vec2::new(14., 0.),
                    Vec2::new(28., 30.),
                );
                let can_set_current = !self.busy
                    && (!native || self.edit_path.is_empty() && layer.visible && !layer.locked);
                #[cfg(any(test, feature = "qa-benchmark"))]
                ui.ctx().data_mut(|d| {
                    for (control, pos) in [
                        ("row", row.rect.center()),
                        ("pencil", pencil.center()),
                        ("eye", row_control(rect, 2).center()),
                        ("lock", row_control(rect, 1).center()),
                        ("options", row_control(rect, 0).center()),
                        ("marker", marker),
                    ] {
                        d.insert_temp(
                            egui::Id::new(format!("qa-layer-{control}-{}", layer.name)),
                            pos,
                        );
                    }
                    d.insert_temp(egui::Id::new(format!("qa-layer-marked-{}", layer.name)), marked);
                    d.insert_temp(egui::Id::new(format!("qa-layer-printable-{}", layer.name)), layer.printable);
                });
                if native {
                    let button = self.row_icon(
                        ui,
                        pencil,
                        if current { "layer_active" } else { "layer_inactive" },
                        if current {
                            self.t("Current drawing layer", "当前绘制图层")
                        } else if can_set_current {
                            self.t("Draw on this layer", "在此图层绘制")
                        } else {
                            self.t("Choose a visible, unlocked layer outside group editing.",
                                "请在组外选择可见且未锁定的图层。")
                        },
                        can_set_current,
                    );
                    if button.clicked() && !current {
                        self.edit(ui.ctx(), json!({"op":"layer_active", "layer":layer.name}));
                    }
                } else if let Some(image) = self.icons.image("tree_cube", 17.0) {
                    image.paint_at(ui, Rect::from_center_size(pencil.center(), Vec2::splat(17.0)));
                }
                // Reserve space inside the name column. Hit targets and the
                // drawing pencil stay fixed when the model selection changes.
                if marked || native && (!layer.printable || layer.opacity < 1.) {
                    egui::Tooltip::for_enabled(&row).show(|ui| {
                        ui.label(&layer.name);
                        if marked {
                            ui.label(self.t("Contains selected items", "包含选中项"));
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if layer.opacity < 1. {
                            ui.label(format!("{} {}%", self.t("Transparency", "透明度"),
                                layer_transparency::percent(layer.opacity)));
                        }
                        if !layer.printable {
                            ui.label(self.t("Marked unprinted", "已标记为不打印"));
                            ui.weak(self.print_flag_hint());
                        }
                    });
                }
                let mut label_rect = if marked {
                    ui.painter().circle_filled(marker, 4., chrome::colors(ui).marker);
                    row.rect.with_max_x(row.rect.right() - 15.)
                } else {
                    row.rect
                };
                let offset = if native { 8. + item.indent(row.rect.width()) } else { 28. };
                if native && !layer.printable {
                    let status = ui.painter().layout_no_wrap(
                        self.t("Unprinted", "不打印").into(),
                        FontId::proportional(13.),
                        chrome::colors(ui).muted,
                    );
                    if label_rect.width() - offset >= status.size().x + 56. {
                        let pos = label_rect.right_center() - Vec2::new(status.size().x + 4., status.size().y * 0.5);
                        ui.painter().galley(pos, status, chrome::colors(ui).muted);
                        label_rect = label_rect.with_max_x(pos.x - 5.);
                    }
                }
                row_text(ui, label_rect, &layer.name, offset, chrome::colors(ui).ink);
                if !selected {
                    ui.painter().hline(
                        (rect.left() + 28.0)..=rect.right(),
                        rect.bottom() - 0.5,
                        Stroke::new(1.0_f32, chrome::colors(ui).line),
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
                    self.layer_tree_switch(ui.ctx(), item, &rows, Some(!layer.visible), None);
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
                    self.layer_tree_switch(ui.ctx(), item, &rows, None, Some(!layer.locked));
                }
                let options = self.row_icon(
                    ui,
                    row_control(rect, 0),
                    "panel_options",
                    self.t("Layer Actions", "图层操作"),
                    !self.busy,
                );
                let rename_enabled = layer.name != formo_api::DEFAULT_LAYER
                    && !self.busy
                    && (!self.is_native()
                        || (layer.visible && !layer.locked && self.edit_path.is_empty()));
                if row.clicked() {
                    let mods = ui.input(|i| i.modifiers);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        // egui counts rapid clicks across an Esc-cancelled dialog as triples.
                        // Consume pairs on the same row, excluding modified selection clicks.
                        let previous = self.layer_rows.rename_click.take();
                        if native && rename_enabled && mods.is_none() {
                            if previous == Some(row.id)
                                && (row.double_clicked() || row.triple_clicked())
                            {
                                self.rename_layer_dialog(layer.name.clone());
                            } else {
                                self.layer_rows.rename_click = Some(row.id);
                            }
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if native && mods.is_none() {
                        row.request_focus();
                        self.layer_rows.keyboard_row = Some(row.id);
                    }
                    if native
                        && self.layer_rows.uses_drawing_layer()
                        && (mods.command || mods.ctrl || mods.shift)
                        && names.contains(&self.active_layer.as_str())
                    {
                        self.layer_rows.single(&self.active_layer);
                    }
                    if native && tree {
                        self.layer_rows.pick_tree(item, &rows, mods);
                    } else {
                        self.layer_rows.pick(
                            &layer.name,
                            &names,
                            native && (mods.command || mods.ctrl),
                            native && mods.shift,
                        );
                    }
                }
                if options.clicked() || row.secondary_clicked() {
                    self.layer_rows.assignment = Some((
                        layer.name.clone(), super::actions::RowTargets::capture(self),
                    ));
                }
                let mut menu = |ui: &mut Ui| {
                    if self.is_native() && self.edit_path.is_empty() {
                        let multi = selected && (self.layer_rows.names.len() > 1
                            || !self.layer_rows.folders.selected.is_empty());
                        let can_isolate = multi || layer.name != formo_api::DEFAULT_LAYER;
                        let isolate = ui.add_enabled(
                            can_isolate && !self.busy,
                            egui::Button::new(if multi {
                                self.t("Isolate Selected Layers", "隔离所选图层")
                            } else {
                                self.t("Isolate Layer", "隔离图层")
                            }),
                        );
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("qa-layer-isolate"), isolate.rect.center())
                        });
                        if isolate.clicked() {
                            if !selected {
                                self.layer_rows.single(&layer.name);
                            }
                            self.isolate_layer_rows(ui.ctx(), Some(&layer.name));
                            ui.close();
                        }
                        if self.layer_isolation.active {
                            let exit = ui.add_enabled(
                                !self.busy,
                                egui::Button::new(self.t("Exit Layer Isolation", "退出图层隔离")),
                            );
                            #[cfg(feature = "qa-benchmark")]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(egui::Id::new("qa-layer-restore"), exit.rect.center())
                            });
                            if exit.clicked() {
                                self.isolate_layer_rows(ui.ctx(), None);
                                ui.close();
                            }
                        }
                        self.layer_print_menu_item(ui, item, &rows);
                        #[cfg(not(target_arch = "wasm32"))]
                        self.layer_style_menu(ui, layer);
                        ui.separator();
                    }
                    if ui
                        .add_enabled(
                            can_set_current && !current,
                            egui::Button::new(self.t("Set Current Layer", "设为当前图层")),
                        )
                        .clicked()
                    {
                        self.layer_rows.single(&layer.name);
                        self.edit(ui.ctx(), json!({"op":"layer_active", "layer":layer.name}));
                        ui.close();
                    }
                    let assign = ui.add_enabled(
                        layer.visible && !layer.locked
                            && self.layer_rows.assignment.as_ref().is_some_and(|(name, pick)| {
                                *name == layer.name && pick.current(self, ui.ctx(), Action::AssignLayer)
                            }),
                        egui::Button::new(self.t("Move Selection Here", "将选区移入此图层")),
                    );
                    #[cfg(feature = "qa-benchmark")]
                    if assign.enabled() {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-assign-here"), assign.rect.center()));
                    }
                    if assign.clicked() {
                        self.layer_rows.single(&layer.name);
                        self.edit(
                            ui.ctx(),
                            json!({"op":"object_layer", "ids":self.selected, "layer":layer.name}),
                        );
                        ui.close();
                    }
                    let rename = ui.add_enabled(
                        rename_enabled,
                        egui::Button::new(self.t("Rename…", "重命名…")),
                    );
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-layer-rename"), rename.rect.center())
                    });
                    if rename.clicked() {
                        self.rename_layer_dialog(layer.name.clone());
                        ui.close();
                    }
                    if native && tree && layer.name != formo_api::DEFAULT_LAYER {
                        self.layer_folder_move_menu(ui, item);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if native {
                        self.layer_removal_menu(ui, &layer.name);
                    }
                };
                let toolbar = chrome::menu(&options).show(&mut menu);
                let context = chrome::context_menu(&row).show(menu);
                if toolbar.is_none() && context.is_none()
                    && self.layer_rows.assignment.as_ref().is_some_and(|(name, _)| *name == layer.name)
                {
                    self.layer_rows.assignment = None;
                }
            });
        }
        if rows.is_empty() {
            ui.label(RichText::new(self.t("No matching layers.", "没有匹配的图层。")).color(chrome::colors(ui).muted));
        }
        let target = self.layer_rows.focus.as_ref().unwrap_or(&self.active_layer);
        if !self.filtering_layers() || names.contains(&target.as_str()) {
            ui.add_space(14.);
            self.layer_properties(ui);
        }
    }

    fn layer_properties(&mut self, ui: &mut Ui) {
        if !self.layer_rows.folders.selected.is_empty() {
            return;
        }
        if self.layer_rows.focus.is_none() && self.layer_rows.anchor.is_some() {
            return;
        }
        let name = self.layer_rows.focus.as_ref().unwrap_or(&self.active_layer);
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
        let count = self.layer_rows.names.len();
        let summary = (count > 1).then(|| {
            if self.chinese {
                format!("已选 {count} 层")
            } else {
                format!("{count} selected")
            }
        });
        if !section_heading(
            ui,
            Section::Layer,
            self.t("Layer properties", "图层属性"),
            summary.as_deref(),
        )
        .0
        {
            return;
        }
        let native = self.is_native();
        let before = ((u16::from(a) * 100 + 127) / 255) as u8;
        let mut opacity = before;
        let mut rgb = [r, g, b];
        let mut change = false;
        let mut automatic = false;
        ui.add_space(6.);
        field_row(ui, self.t("Color", "颜色"), |ui| {
            ui.add_enabled_ui(
                !self.busy && (!native || layer.visible && !layer.locked),
                |ui| {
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
                },
            );
        });
        if !native {
            field(
                ui,
                self.t("Opacity", "不透明度"),
                &format!("{opacity}%"),
            );
        } else if self.edit_path.is_empty() {
            #[cfg(not(target_arch = "wasm32"))]
            let targets = self.layer_style_targets(&layer);
            ui.add_space(7.);
            field_row(ui, self.t("Transparency", "透明度"), |ui| {
                let compact = ui.available_width() < if self.chinese { 194. } else { 216. };
                ui.spacing_mut().item_spacing.x = if compact { 3. } else { 8. };
                #[cfg(not(target_arch = "wasm32"))]
                self.layer_transparency_control(ui, &layer, &targets, compact);
                let multi = count > 1 && self.layer_rows.names.contains(&layer.name);
                let mixed = multi && self.layers.iter().any(|l| {
                    l.printable != layer.printable && self.layer_rows.names.contains(&l.name)
                });
                let mut printable = layer.printable;
                let toggle = ui.add_enabled(
                    self.folder_writable(),
                    egui::Checkbox::new(&mut printable, if compact {
                        self.t("Print", "打印")
                    } else {
                        self.t("Printable", "可打印")
                    })
                        .indeterminate(mixed),
                );
                layer_folders::qa(ui, "qa-layer-print-property", &toggle);
                if toggle.changed() {
                    let names = if multi {
                        self.layer_rows.names.clone()
                    } else {
                        std::collections::BTreeSet::from([layer.name.clone()])
                    };
                    self.set_layer_printable(ui.ctx(), names, printable);
                }
                toggle.on_hover_text(self.print_flag_hint());
            });
            #[cfg(not(target_arch = "wasm32"))]
            self.layer_pen_controls(ui, &layer, &targets);
        }
        if automatic {
            self.edit_layer_rows(
                ui.ctx(),
                json!({"op":"layer_color", "layer":layer.name, "rgba":null}),
            );
        } else if change && (rgb != [r, g, b] || opacity != before || !layer.custom_color) {
            let alpha = if opacity == before {
                u16::from(a)
            } else {
                (u16::from(opacity) * 255 + 50) / 100
            };
            let command = if native && opacity == before {
                json!({"op":"layer_rgb","layer":layer.name,"rgb":rgb})
            } else if native && rgb == [r, g, b] {
                json!({"op":"layer_opacity","layer":layer.name,"alpha":alpha,"fallback_rgb":rgb})
            } else {
                json!({"op":"layer_color","layer":layer.name,"rgba":[rgb[0],rgb[1],rgb[2],alpha]})
            };
            self.edit_layer_rows(ui.ctx(), command);
        }
        self.layer_drafting(ui, &layer);
    }

    fn display_panel(&mut self, ui: &mut Ui) {
        self.panel_heading(ui, self.t("Display", "显示"));
        self.appearance_panel(ui);
    }

    fn outliner_layer_heading(
        &mut self,
        ui: &mut Ui,
        head: &super::outliner_order::Heading,
        layer: Option<(bool, bool)>,
        filtering: bool,
        row_height: f32,
        text_size: f32,
    ) {
        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), row_height));
        let controls = rect.with_max_x(rect.right() - 7.);
        let title = rect.with_max_x(rect.right() - 63.);
        let response = ui.interact(
            title,
            ui.id().with("title"),
            if filtering {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let label = format!("{} · {}", head.name, head.count);
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::CollapsingHeader,
                !filtering,
                !head.folded,
                &label,
            )
        });
        chrome::paint_control(ui, &response, rect, false);
        chevron(
            ui.painter(),
            rect.left_center() + Vec2::new(9., 0.),
            !head.folded,
        );
        row_label(ui, title, &label, 23., chrome::medium(text_size), chrome::colors(ui).muted);
        let eye = row_control(controls, 0);
        let lock = row_control(controls, 1);
        #[cfg(any(test, feature = "qa-benchmark"))]
        if ui.is_rect_visible(rect) {
            ui.ctx().data_mut(|d| {
                for (prefix, area) in [("", title), ("eye-", eye), ("lock-", lock)] {
                    d.insert_temp(
                        egui::Id::new(format!("qa-tree-layer-{prefix}{}", head.name)),
                        area.center(),
                    );
                }
            });
        }
        let editable = !self.busy && self.edit_path.is_empty();
        if response.clicked() {
            let double = self.tree_order.heading_click.take() == Some(response.id)
                && (response.double_clicked() || response.triple_clicked());
            if double && editable && layer == Some((true, false)) {
                self.tree_order.folded.remove(&head.name);
                self.begin_selection_change();
                self.selected.clear();
                self.hidden_selection.clear();
                for row in self
                    .objects
                    .iter()
                    .filter(|o| o.kind == "group" && o.layer == head.name && !o.locked)
                {
                    if row.hidden {
                        self.hidden_selection.push(row.id.clone());
                    } else if row.editable {
                        self.selected.push(row.id.clone());
                    }
                }
                self.group_click = None;
            } else {
                self.tree_order.heading_click = Some(response.id);
                if head.folded {
                    self.tree_order.folded.remove(&head.name);
                } else {
                    self.tree_order.folded.insert(head.name.clone());
                }
            }
        }
        let Some((visible, locked)) = layer else {
            return;
        };
        let label = if visible {
            self.t("Hide Layer", "隐藏图层")
        } else {
            self.t("Show Layer", "显示图层")
        };
        let icon = if visible {
            "tree-eye"
        } else {
            "tree-inherited_eye_off"
        };
        // An outliner heading names one layer. Do not inherit a multi-row
        // selection left behind in the Layers panel.
        if self.row_icon(ui, eye, icon, label, editable).clicked() {
            self.edit(
                ui.ctx(),
                json!({"op":"layer_visible","layer":head.name,"visible":!visible}),
            );
        }
        let label = if locked {
            self.t("Unlock Layer", "解锁图层")
        } else {
            self.t("Lock Layer", "锁定图层")
        };
        let icon = if locked {
            "tree-lock"
        } else {
            "tree-lock_open"
        };
        if self.row_icon(ui, lock, icon, label, editable).clicked() {
            self.edit(
                ui.ctx(),
                json!({"op":"layer_lock","layer":head.name,"locked":!locked}),
            );
        }
    }

    pub(super) fn can_unlock_row(&self, id: &str) -> bool {
        if self.edit_path.is_empty() {
            return true;
        }
        self.edit_instances.is_none() && self.objects.iter().any(|o| {
            o.id == id && o.locked && !o.hidden
                && self.layers.iter().any(|l| l.name == o.layer && l.visible && !l.locked)
        })
    }

    fn inspector_selection(&self) -> InspectorSelection {
        let objects = self.selected.len() + self.hidden_selection.len();
        let geometry = self
            .part_selection
            .as_deref()
            .filter(|part| part.matches(&self.selected))
            .map_or(objects, |part| {
                // Closed groups and component instances have no picked mesh
                // rows. Count each occurrence once, never its shared definition.
                part.counts().into_iter().sum::<usize>()
                    + part.parts().filter(|row| row.closed()).count()
                    + self.hidden_selection.len()
            });
        InspectorSelection {
            items: geometry
                + self.selected_guides.len()
                + self.annotations.selected_labels.len()
                + self.annotations.selected_dimensions.len(),
            objects,
        }
    }

    pub(super) fn release_search_focus(&self, ctx: &Context) {
        ctx.memory_mut(|m| {
            for field in ["outliner-search", "layer-search"] {
                m.surrender_focus(egui::Id::new((field, &self.session)));
            }
        });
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
        let heading = ui.painter().text(
            title.left_center(),
            Align2::LEFT_CENTER,
            self.t("Outliner", "模型结构"),
            chrome::medium(if compact { 18.0 } else { 20.0 }),
            chrome::colors(ui).ink,
        );
        let selected = self.inspector_selection();
        let title = if self.is_native() {
            self.outliner_order_menu(ui, title);
            title.with_max_x(title.right() - 34.)
        } else {
            title
        };
        if selected.items > 0 {
            let font = FontId::proportional(14.0);
            let layout = |show_objects| {
                ui.painter().layout_no_wrap(
                    selected.label(self.chinese, show_objects),
                    font.clone(),
                    chrome::colors(ui).muted,
                )
            };
            let mut text = layout(!compact);
            if !compact && text.size().x > title.right() - heading.right() - 8.0 {
                text = layout(false);
            }
            let rect = Align2::RIGHT_CENTER.anchor_size(title.right_center(), text.size());
            ui.painter().galley(rect.min, text, chrome::colors(ui).muted);
        }

        let hint = self.t("Search objects…", "搜索对象…");
        ui.add_space(6.);
        let search_response = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            let filter_width = if self.chinese { 82. } else { 124. };
            let width = if self.is_native() {
                (width - filter_width - ui.spacing().item_spacing.x).max(1.)
            } else {
                width
            };
            let response = search_input(
                ui,
                egui::TextEdit::singleline(&mut self.search)
                    .id(egui::Id::new(("outliner-search", &self.session))),
                hint,
                Vec2::new(width, 32.0),
                self.icons.image("search", 16.0),
            );
            if self.is_native() {
                ui.spacing_mut().interact_size.y = 32.;
                self.outliner_filter_menu(ui, filter_width);
                response.on_hover_text(self.t(
                    "Search by name, layer or type. * matches any text and ? matches one character.",
                    "按名称、图层或类型搜索。* 匹配任意文字，? 匹配一个字符。",
                ))
            } else {
                response
            }
        }).inner;
        if std::mem::take(&mut self.focus_outliner) {
            search_response.request_focus();
            search_response.scroll_to_me(Some(Align::TOP));
        }
        if self.document_name.is_empty() {
            return;
        }

        let root_state = ui.id().with("document_expanded");
        let mut expanded = ui
            .data(|data| data.get_temp::<bool>(root_state))
            .unwrap_or(true);
        ui.add_space(if compact { 8.0 } else { 10.0 });
        let (_, root_rect) = ui.allocate_space(egui::vec2(width, row_height));
        let root = ui.interact(root_rect, ui.id().with("document_root"), Sense::click());
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-tree-root"), root.rect.center()));
        if root.clicked() {
            expanded = !expanded;
            ui.data_mut(|data| data.insert_temp(root_state, expanded));
        }
        root.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::CollapsingHeader,
                true,
                expanded,
                self.document_label(),
            )
        });
        chrome::paint_control(ui, &root, root.rect, false);
        self.group_drop(ui, &root, root_rect, None, &self.document_label().to_owned());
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
            chrome::colors(ui).muted,
            Stroke::NONE,
        ));
        if let Some(icon) = self.icons.image("tree-document", 18.0) {
            let center = root.rect.left_center() + Vec2::new(32.0, 0.0);
            icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
        }
        row_label(
            ui,
            root.rect,
            self.document_label(),
            46.0,
            chrome::medium(text_size),
            chrome::colors(ui).ink,
        );
        root.on_hover_text(self.document_label());
        if !expanded && !self.outliner_filter.active(self.search.trim()) {
            return;
        }
        let search = self.search.trim().to_lowercase();
        #[cfg(feature = "qa-benchmark")]
        let probe = egui::Id::new(("qa-tree-filter-click", &self.session));
        #[cfg(feature = "qa-benchmark")]
        let probed = ui.ctx().data(|d| d.get_temp::<String>(probe));
        let _rows = egui::ScrollArea::vertical()
            .id_salt("object_rows")
            .max_height(217.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut matched = false;
                let mut rows = Vec::new();
                let mut headings = std::collections::HashMap::new();
                let matches = (self.is_native() && self.outliner_filter.active(&search))
                    .then(|| self.matching_groups(&search));
                if !self.outliner_groups.is_empty() {
                    let context_groups: std::collections::HashMap<_, _> = self
                        .objects
                        .iter()
                        .filter(|object| object.kind == "group")
                        .map(|object| (object.id.as_str(), object.editable))
                        .collect();
                    self.tree_order.prepare(&self.outliner_groups, &self.layers, &mut self.layer_order);
                    let groups = self.tree_order.rows(&self.outliner_groups, matches.as_ref(), &mut headings);
                    rows.extend(groups.map(|group| {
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
                            group.material.clone(),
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
                                object.material.clone(),
                            )
                        }),
                );
                if let Some(found) = &matches {
                    rows.retain(|(id, ..)| found.hits.contains(id) || found.parents.contains(id));
                } else if !search.is_empty() {
                    rows.retain(|(_, name, ..)| name.to_lowercase().contains(&search));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if let Some((egui::Key::Tab, out)) = self.outliner_step {
                    self.outliner_step = None;
                    // Never skip a locked sibling to reach a different group.
                    let visible: Vec<_> = rows.iter()
                        .filter(|(id, _, _, _, _, _, group, inside, _)| *group && *inside
                            && !headings.get(id).is_some_and(|head| head.folded))
                        .map(|row| row.0.as_str()).collect();
                    self.indent_tree_rows(ui.ctx(), &visible, out);
                }
                // Keep the visual order. Only a navigation gesture needs a
                // separate list of eligible siblings in this editing scope.
                let (row_modifiers, row_release) = ui.input(|i| tree_primary(i, false));
                #[cfg(not(target_arch = "wasm32"))]
                let siblings: Vec<_> = if self.is_native()
                    && (self.outliner_step.is_some()
                        || (row_modifiers == egui::Modifiers::SHIFT
                            && ui.input(|i| i.pointer.primary_released())))
                {
                    rows.iter()
                        .filter(|(id, _, _, hidden, locked, editable, _, inside, _)| {
                            *inside && !*locked && (*editable || *hidden)
                                && !headings.get(id).is_some_and(|head| head.folded)
                                && matches.as_ref().is_none_or(|found| found.hits.contains(id))
                        })
                        .map(|(id, _, _, hidden, ..)| (id.clone(), *hidden))
                        .collect()
                } else {
                    vec![]
                };
                #[cfg(not(target_arch = "wasm32"))]
                let next = self.navigate_outliner(&siblings, (ui.clip_rect().height() / row_height).max(1.) as usize);
                let local_hide = (self.is_native() && self.local_selection())
                    .then(|| self.enabled(Action::Hide, ui.ctx()));
                let mut heading_layers = std::collections::HashMap::new();
                if !headings.is_empty() {
                    heading_layers.extend(self.layers.iter().map(|l| (l.name.clone(), (l.visible, l.locked))));
                }
                let native_locks = self.is_native() && self.edit_instances.is_none();
                let root_controls = native_locks && self.edit_path.is_empty();
                let allow_drag = !self.is_native() || self.can_start_tree_drag();
                let visible_count = self.isolation_count();
                // Hiding a previously selected sibling puts it in hidden_selection.
                // This blocks a new isolation, but must not block restoring that sibling.
                let exit_count = self.can_exit_isolation().then(|| {
                    visible_count.unwrap_or_else(|| self.objects.iter().filter(|o| !o.hidden).count())
                });
                let can_lock_selected = native_locks && !self.selected.is_empty()
                    && self.can_lock_outliner_rows(ui.ctx());
                // Project large selections once on passive frames. Use live
                // membership on clicks, keys and touches (a long press can
                // trigger a context menu even on a frame with no new event).
                let members = if self.selected.len() + self.hidden_selection.len() > 16
                    && !rows.is_empty()
                    && ui.input(|i| {
                        !i.any_touches() && i.events.iter().all(|event| matches!(event,
                            egui::Event::PointerMoved(_) | egui::Event::MouseMoved(_) | egui::Event::MouseWheel { .. }
                        ))
                    })
                {
                    use std::collections::HashSet;
                    let active: HashSet<_> = self.selected.iter().collect();
                    let hidden: HashSet<_> = self.hidden_selection.iter().collect();
                    rows.iter()
                        .map(|(id, ..)| (active.contains(id), hidden.contains(id)))
                        .collect()
                } else {
                    Vec::new()
                };
                for (index, (id, name, depth, hidden, locked, editable, group, in_context, paint))
                    in rows.into_iter().enumerate()
                {
                    matched = true;
                    if let Some(head) = headings.remove(&id) {
                        let layer = heading_layers.get(head.name.as_str()).copied();
                        ui.push_id(("tree-layer", &head.name), |ui| {
                            self.outliner_layer_heading(ui, &head, layer, matches.is_some(), row_height, text_size);
                        });
                        if head.folded { continue; }
                    }
                    ui.push_id(&id, |ui| {
                        let (member, hidden_member) = members.get(index).copied().unwrap_or_else(|| {
                            (self.selected.contains(&id), self.hidden_selection.contains(&id))
                        });
                        let selected = member || hidden_member || self.focused_object.as_ref() == Some(&id);
                        let draggable = group && allow_drag && !locked && !self.busy && (!self.is_native() || !hidden);
                        let (_, line) =
                            ui.allocate_space(egui::vec2(ui.available_width(), row_height));
                        let indent = 22.0 + depth.min(7) as f32 * 12.0;
                        let rect = line.with_min_x(line.left() + indent);
                        if self.tree_order.branches.contains(&id) {
                            let area = line.with_min_x(rect.left() - 20.).with_max_x(rect.left());
                            let open = matches.is_some() || !self.tree_order.collapsed.contains(&id);
                            let arrow = ui.interact(area, ui.id().with("branch"),
                                if matches.is_some() { Sense::hover() } else { Sense::click() });
                            arrow.widget_info(|| egui::WidgetInfo::selected(
                                egui::WidgetType::CollapsingHeader, matches.is_none(), open, &name,
                            ));
                            if ui.is_rect_visible(area) {
                                chrome::paint_control(ui, &arrow, area, false);
                                chevron(ui.painter(), area.center(), open);
                            }
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            ui.ctx().data_mut(|d| d.insert_temp(
                                egui::Id::new(format!("qa-tree-branch-{id}")), area.center(),
                            ));
                            if arrow.clicked() {
                                if open {
                                    self.tree_order.collapsed.insert(id.clone());
                                } else {
                                    self.tree_order.collapsed.remove(&id);
                                }
                            }
                        }
                        let lock_button = locked || native_locks && group && in_context;
                        let buttons = if root_controls && group { 3 } else if lock_button { 2 } else { 1 };
                        let show_paint = self.is_native() && in_context && self.edit_instances.is_none()
                            && !self.materials.is_empty() && rect.width() >= 105. + buttons as f32 * 28.;
                        let row = row_response(
                            ui,
                            rect,
                            &name,
                            selected,
                            7. + (buttons + usize::from(show_paint)) as f32 * 28.,
                            draggable,
                        );
                        #[cfg(not(target_arch = "wasm32"))]
                        if next.as_ref() == Some(&id) {
                            row.request_focus();
                            row.scroll_to_me(None);
                            self.outliner_row = Some((row.id, id.clone()));
                        }
                        #[cfg(any(test, feature = "qa-benchmark"))]
                        if ui.is_rect_visible(row.rect) {
                            ui.ctx().data_mut(|d| d.insert_temp(
                                egui::Id::new(format!("qa-tree-row-{id}")), row.rect.center(),
                            ));
                        }
                        #[cfg(feature = "qa-benchmark")]
                        if probed.as_ref() == Some(&id) {
                            ui.ctx().data_mut(|d| d.insert_temp(
                                probe.with("row"), (row.rect, row.interact_rect),
                            ));
                            if row.clicked() || ui.input(|i| i.pointer.primary_released()) {
                                eprintln!("tree-filter release id={id} clicked={} ctrl={} hovered={}",
                                    row.clicked(), row_modifiers.ctrl, row.contains_pointer());
                            }
                        }
                        if group {
                            if draggable && row.drag_started_by(egui::PointerButton::Primary) {
                                let ids = if self.selected.contains(&id)
                                    || self.hidden_selection.contains(&id)
                                {
                                    self.selected
                                        .iter()
                                        .chain(&self.hidden_selection)
                                        .filter(|id| {
                                            self.is_native() || self.outliner_groups
                                                .iter()
                                                .any(|group| &group.id == *id && !group.locked)
                                        })
                                        .cloned()
                                        .collect()
                                } else {
                                    vec![id.clone()]
                                };
                                egui::DragAndDrop::set_payload(ui.ctx(), GroupDrag {
                                    ids,
                                    session: self.session.clone(),
                                    revision: self.modeling.revision().map(str::to_owned),
                                });
                            }
                            self.group_drop(ui, &row, rect, Some(&id), &name);
                        }
                        // Keep clipped rows focusable and reachable by keyboard and
                        // accessibility tools, including a pending scroll-to-row.
                        let row = if ui.is_rect_visible(row.rect) {
                            let center = row.rect.left_center() + egui::vec2(21.0, 0.0);
                            if let Some(icon) = self.icons.image("tree_cube", 18.0) {
                                icon.paint_at(ui, Rect::from_center_size(center, Vec2::splat(18.0)));
                            }
                            let display_name = outliner_display_name(&name);
                            row_label(
                                ui,
                                row.rect,
                                &display_name,
                                38.0,
                                FontId::proportional(text_size),
                                if editable || (group && !hidden && !locked) {
                                    chrome::colors(ui).ink
                                } else {
                                    chrome::colors(ui).muted
                                },
                            );
                            row.on_hover_text(display_name.as_ref())
                        } else {
                            row
                        };
                        let controls = rect.with_max_x(rect.right() - 7.0);
                        #[cfg(any(test, feature = "qa-benchmark"))]
                        if ui.is_rect_visible(row_control(controls, 0)) {
                            ui.ctx().data_mut(|d| d.insert_temp(
                                egui::Id::new(format!("qa-tree-eye-{id}")),
                                row_control(controls, 0).center(),
                            ));
                        }
                        if show_paint && ui.is_rect_visible(rect) {
                            self.row_paint(ui, row_control(controls, buttons), &id, member, editable && !hidden && !locked, paint.as_deref());
                        }
                        let local = member && local_hide.is_some();
                        let enabled = !self.busy && (editable || (hidden && in_context));
                        if self
                            .row_icon(
                                ui,
                                row_control(controls, 0),
                                if hidden {
                                    "tree-inherited_eye_off"
                                } else {
                                    "tree-eye"
                                },
                                if local {
                                    self.t("Hide Selection", "隐藏选区")
                                } else if hidden {
                                    self.t("Show Object", "显示对象")
                                } else {
                                    self.t("Hide Object", "隐藏对象")
                                },
                                enabled && (!member || local_hide.unwrap_or(true)),
                            )
                            .clicked()
                        {
                            if local {
                                self.run(ui.ctx(), Action::Hide);
                                return;
                            }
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
                        if lock_button || root_controls && group {
                            let area = row_control(controls, 1);
                            let enabled = !self.busy && in_context && (!self.is_native() || native_locks)
                                && (if locked { self.can_unlock_row(&id) } else { editable && (!member || can_lock_selected) });
                            let label = if locked {
                                self.t("Unlock object", "解锁对象")
                            } else if member && self.selected.len() > 1 {
                                self.t("Lock selected objects", "锁定所选对象")
                            } else {
                                self.t("Lock object", "锁定对象")
                            };
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            if ui.is_rect_visible(area) {
                                ui.ctx().data_mut(|d| d.insert_temp(
                                    egui::Id::new(format!("qa-tree-lock-{id}")), area.center(),
                                ));
                            }
                            let icon = if locked { "tree-lock" } else { "tree-lock_open" };
                            if self.row_icon(ui, area, icon, label, enabled).clicked() {
                                if locked {
                                    self.edit(ui.ctx(), json!({"op":"object_unlock", "id":id}));
                                } else if member {
                                    if self.can_lock_outliner_rows(ui.ctx()) {
                                        self.edit(ui.ctx(), json!({"op":"object_lock", "ids":self.selected}));
                                    }
                                } else {
                                    self.edit(ui.ctx(), json!({"op":"object_lock", "id":id}));
                                }
                            }
                        }
                        if root_controls && group {
                            let area = row_control(controls, 2);
                            let count = if member { self.selected.len() } else { 1 };
                            let exit = editable && in_context && !hidden && exit_count == Some(count);
                            let enabled = editable && in_context && !hidden
                                && (exit || visible_count.is_some_and(|n| n > count));
                            let label = if exit {
                                self.t("Exit object isolation", "退出对象隔离")
                            } else if count > 1 {
                                self.t("Isolate selected objects", "隔离所选对象")
                            } else {
                                self.t("Isolate object", "隔离对象")
                            };
                            #[cfg(any(test, feature = "qa-benchmark"))]
                            if ui.is_rect_visible(area) {
                                ui.ctx().data_mut(|d| d.insert_temp(
                                    egui::Id::new(format!("qa-tree-isolate-{id}")), area.center(),
                                ));
                            }
                            if self.row_icon(ui, area, "tree-isolate", label, enabled).clicked() {
                                self.isolate_rows(ui.ctx(), (!exit).then_some(id.as_str()));
                            }
                        }
                        let nested_instance = self.is_native() && group && !in_context
                            && self.edit_instances.is_none()
                            && (row.secondary_clicked() && self.outliner_groups.iter()
                                .any(|g| g.id == id && g.definition.is_some()));
                        if row.clicked() || (row.secondary_clicked() && !nested_instance) {
                            let modifiers = if row.clicked_by(egui::PointerButton::Primary) {
                                row_modifiers
                            } else {
                                ui.input(|i| i.modifiers)
                            };
                            #[cfg(not(target_arch = "wasm32"))]
                            if row.clicked()
                                && !self.busy
                                && self.tool == Tool::Select
                                && modifiers == egui::Modifiers::SHIFT
                                && self.extend_outliner_range(&siblings, &id)
                            {
                                row.request_focus();
                                self.outliner_row = Some((row.id, id.clone()));
                                return;
                            }
                            if editable {
                                if row.clicked() {
                                    let group = (!modifiers.shift && !modifiers.ctrl)
                                        .then_some(id.as_str());
                                    if self.busy || !self.double_click_group_at(ui.ctx(), group, row_release) {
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
                                    "Open the parent group to edit this item. Esc exits the current group.",
                                    "双击进入所属组后可编辑此项。按 Esc 退出当前组。"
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
                            #[cfg(not(target_arch = "wasm32"))]
                            if self.is_native()
                                && self.tool == Tool::Select
                                && row.clicked()
                                && !self.busy
                                && (self.selected.contains(&id) || self.hidden_selection.contains(&id))
                            {
                                row.request_focus();
                                self.outliner_row = Some((row.id, id.clone()));
                                if !self.local_selection()
                                    && !self.part_selection.as_ref().is_some_and(|p| p.requires_element_rows())
                                {
                                    self.outliner_anchor = Some(id.clone());
                                }
                            }
                        }
                        chrome::context_menu(&row).show(|ui| {
                            #[cfg(not(target_arch = "wasm32"))]
                            if self.is_native() && self.edit_instances.is_none()
                                && self.outliner_groups.iter().any(|g| g.id == id && g.definition.is_some())
                            {
                                ui.set_min_width(216.);
                                let enabled = !self.busy && (!in_context
                                    || self.enabled(Action::ExpandSelection(super::actions::SelectionExpansion::Definition), ui.ctx()));
                                let label = self.t("Select All Instances", "选择同定义实例");
                                let item = chrome::menu_row(ui, label, "", false, enabled);
                                #[cfg(any(test, feature = "qa-benchmark"))]
                                ui.ctx().data_mut(|d| d.insert_temp(
                                    egui::Id::new("qa-tree-instances"), item.rect.center(),
                                ));
                                if item.clicked() {
                                    ui.close();
                                    self.select_instances(ui.ctx(), (!in_context).then_some(id.as_str()));
                                }
                                if !in_context { return; }
                            }
                            let current = in_context && (self.selected.contains(&id) || self.hidden_selection.contains(&id));
                            self.member_menu_rows(ui, current, |app, ui, explain_unique, explain_explode| {
                                if app.is_native() && app.enabled(Action::MakeGroup, ui.ctx()) {
                                    app.menu_item(ui, Action::MakeGroup);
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
                                    if action == Action::Explode && explain_explode
                                        || action == Action::MakeUnique && explain_unique
                                        || app.enabled(action, ui.ctx())
                                    {
                                        app.menu_item(ui, action);
                                    }
                                }
                                app.selection_menu(ui, true);
                            });
                        });
                    });
                }
                matched |= self.outliner_sections(ui, &search);
                if !matched && self.outliner_filter.active(&search) {
                    ui.label(
                        RichText::new(self.t("No matching objects.", "没有匹配的对象。"))
                            .color(chrome::colors(ui).muted),
                    );
                }
            });
        #[cfg(feature = "qa-benchmark")]
        if probed.is_some() {
            ui.ctx().data_mut(|d| d.insert_temp(probe.with("list"), _rows.state.offset.y));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn begin_outliner_input(&mut self, ctx: &Context) {
        self.outliner_step = None;
        if self.outliner_row.is_none() && self.outliner_anchor.is_none() {
            return;
        }
        // A frame can contain both loss and return of window focus.
        let (interrupted, pressed, extend) = ctx.input(|i| {
            (
                !i.focused
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::WindowFocused(false))),
                i.pointer.any_pressed(),
                tree_primary(i, true).0 == egui::Modifiers::SHIFT,
            )
        });
        let inactive = interrupted
            || self.tool != Tool::Select
            || self.panel != Panel::Structure
            || !self.inspector_visible(ctx);
        if inactive || (pressed && !extend) {
            self.outliner_anchor = None;
        }
        if (inactive || pressed)
            && let Some((row, _)) = self.outliner_row.take()
        {
            ctx.memory_mut(|m| m.surrender_focus(row));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn navigate_outliner(&mut self, rows: &[(String, bool)], page: usize) -> Option<String> {
        use egui::Key;
        let (key, extend) = self.outliner_step.take()?;
        let (_, current) = self.outliner_row.as_ref()?;
        let i = rows.iter().position(|(id, _)| id == current)?;
        let last = rows.len() - 1;
        let next = match key {
            Key::Home => 0,
            Key::End => last,
            Key::ArrowUp => i.saturating_sub(1),
            Key::ArrowDown => (i + 1).min(last),
            Key::PageUp => i.saturating_sub(page),
            Key::PageDown => (i + page).min(last),
            _ => return None,
        };
        let (target, hidden) = &rows[next];
        if extend {
            if !self.extend_outliner_range(rows, target) {
                return None;
            }
        } else {
            self.select_outliner_row(target, egui::Modifiers::NONE, *hidden);
            self.outliner_anchor = Some(target.clone());
        }
        self.group_click = None;
        Some(target.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn extend_outliner_range(&mut self, rows: &[(String, bool)], target: &str) -> bool {
        let Some(anchor) = &self.outliner_anchor else {
            return false;
        };
        if self.local_selection()
            || self.part_selection.as_ref().is_some_and(|p| p.requires_element_rows())
            || !self.selected_guides.is_empty()
            || !self.annotations.selected_labels.is_empty()
            || !self.annotations.selected_dimensions.is_empty()
            || !(self.selected.contains(anchor) || self.hidden_selection.contains(anchor))
        {
            return false;
        }
        let Some(start) = rows.iter().position(|(id, _)| id == anchor) else {
            return false;
        };
        let Some(end) = rows.iter().position(|(id, _)| id == target) else {
            return false;
        };
        let anchor = self.outliner_anchor.take();
        self.begin_selection_change();
        self.outliner_anchor = anchor;
        self.selected.clear();
        self.hidden_selection.clear();
        for (id, hidden) in &rows[start.min(end)..=start.max(end)] {
            if *hidden {
                self.hidden_selection.push(id.clone());
            } else {
                self.selected.push(id.clone());
            }
        }
        self.group_click = None;
        self.error = None;
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn outliner_row_key(&mut self, ctx: &Context) -> bool {
        let Some((row, id)) = &self.outliner_row else {
            return false;
        };
        if self.panel != Panel::Structure
            || !self.inspector_visible(ctx)
            || self.tool != Tool::Select
            || !self.is_native()
            || !ctx.input(|i| i.focused)
            || !ctx.memory(|m| m.has_focus(*row))
            || !(self.selected.contains(id) || self.hidden_selection.contains(id))
        {
            self.outliner_row = None;
            return false;
        }
        use egui::{Key, Modifiers};
        let tab = ctx.input_mut(|i| {
            // A fast Shift release can share this frame. Use the modifiers
            // from the key-down event, not the state at the end of the frame.
            let (mods, initial) = i.events.iter().find_map(|e| match e {
                egui::Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } => Some((*modifiers, !repeat)),
                _ => None,
            })?;
            if !(mods.is_none() || mods == Modifiers::SHIFT) {
                return None;
            }
            i.consume_key(mods, Key::Tab)
                .then_some((initial, mods.shift))
        });
        if let Some((initial, out)) = tab {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.outliner_step = initial.then_some((Key::Tab, out));
            return true;
        }
        self.outliner_step = ctx.input_mut(|i| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
                Key::PageUp,
                Key::PageDown,
            ]
            .into_iter()
            .find_map(|key| {
                let mods = i.events.iter().find_map(|event| match event {
                    egui::Event::Key {
                        key: k,
                        pressed: true,
                        modifiers,
                        ..
                    } if *k == key && (modifiers.is_none() || *modifiers == Modifiers::SHIFT) => {
                        Some(*modifiers)
                    }
                    _ => None,
                })?;
                i.consume_key(mods, key).then_some((key, mods.shift))
            })
        });
        if self.outliner_step.is_some() {
            // egui schedules directional focus before the workbench consumes
            // the key. Keep it on the row chosen from the filtered tree.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            return true;
        }
        let Some((key, repeat)) = ctx.input_mut(|i| {
            if !i.modifiers.is_none() {
                return None;
            }
            let key = [Key::Space, Key::Enter, Key::F2]
                .into_iter()
                .find(|&key| i.key_pressed(key))?;
            let repeat = !i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key
                )
            });
            i.consume_key(Modifiers::NONE, key).then_some((key, repeat))
        }) else {
            return false;
        };
        // Never let a held Space repeatedly change saved visibility.
        if repeat {
            return true;
        }
        let action = match key {
            Key::Space if !self.hidden_selection.is_empty() => Action::Show,
            Key::Space => Action::Hide,
            Key::Enter if self.hidden_selection.is_empty() => Action::EnterGroup,
            Key::F2 if self.selected.len() + self.hidden_selection.len() > 1 => {
                Action::RenameSelection
            }
            Key::F2 => Action::Rename,
            _ => return true,
        };
        if self.enabled(action, ctx) {
            self.group_click = None;
            self.run(ctx, action);
        }
        true
    }

    pub(super) fn select_outliner_row(
        &mut self,
        id: &str,
        modifiers: egui::Modifiers,
        hidden: bool,
    ) {
        if modifiers.ctrl
            && modifiers.shift
            && !self
                .selected
                .iter()
                .chain(&self.hidden_selection)
                .any(|row| row == id)
        {
            return;
        }
        if self
            .hidden_motion_hint()
            .is_some_and(|hint| self.error.as_deref() == Some(hint))
        {
            self.error = None;
        }
        if self.is_native() && (modifiers.ctrl || modifiers.shift) {
            // A modified tree click changes geometry membership only.
            let guides = std::mem::take(&mut self.selected_guides);
            let labels = std::mem::take(&mut self.annotations.selected_labels);
            let dimensions = std::mem::take(&mut self.annotations.selected_dimensions);
            self.change_outliner_row(id, modifiers, hidden);
            self.selected_guides = guides;
            self.annotations.selected_labels = labels;
            self.annotations.selected_dimensions = dimensions;
        } else {
            self.change_outliner_row(id, modifiers, hidden);
        }
    }

    fn change_outliner_row(&mut self, id: &str, modifiers: egui::Modifiers, hidden: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && (modifiers.ctrl || modifiers.shift)
            && let Some(parts) = self.part_selection.as_deref().filter(|p| p.requires_element_rows())
        {
            use crate::viewport::BoundaryPick;
            if hidden || !self.hidden_selection.is_empty() {
                self.error = Some(self.hidden_part_hint().into());
                return;
            }
            let next = match parts
                .matches(&self.selected)
                .then(|| self.viewport.toggle_outliner_part(parts, id))
                .flatten()
            {
                Some(BoundaryPick::Selected(part)) => Some(part),
                Some(BoundaryPick::ClearParts) => None,
                _ => {
                    self.error = Some(
                        self.t(
                            "Check the editable geometry before selecting.",
                            "请先核对当前可编辑几何。",
                        )
                        .into(),
                    );
                    return;
                }
            };
            self.replace_visible_parts(next, true);
            return;
        }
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

    pub(super) fn set_outliner_visibility(&mut self, ctx: &Context, ids: &[String], visible: bool) {
        let op = if visible {
            "object_show"
        } else {
            "object_hide"
        };
        self.edit(ctx, json!({"op":op, "ids":ids}));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn indent_tree_rows(&mut self, ctx: &Context, visible: &[&str], out: bool) {
        let Some((_, current)) = &self.outliner_row else {
            return;
        };
        let Some(i) = visible.iter().position(|id| *id == current) else {
            return;
        };
        let target = if out {
            let Some((_, ancestors)) = self.python_console.edit_ids.split_last() else {
                return;
            };
            ancestors.last().map(String::as_str)
        } else {
            let Some(prev) = i.checked_sub(1) else {
                return;
            };
            Some(visible[prev])
        };
        if !self.can_drop_groups(&self.selected, target) {
            return;
        }
        let Some((path, destination)) = self.tree_drop_paths(&self.selected, target) else {
            return;
        };
        self.group_click = None;
        self.edit(ctx,json!({"op":"group_reparent","ids":self.selected,"path":path,"destination":destination}));
    }

    fn can_start_tree_drag(&self) -> bool {
        !self.local_selection()
            && self.tool == Tool::Select
            && self.edit_instances.is_none()
            && self.hidden_selection.is_empty()
            && self.selected_guides.is_empty()
            && self.annotations.selected_dimensions.is_empty()
            && self.annotations.selected_labels.is_empty()
            && self.annotations.selected_plane.is_none()
            && !self.object_isolation.active()
            && self.modeling.revision().is_some()
    }

    fn tree_drop_paths(
        &self,
        ids: &[String],
        target: Option<&str>,
    ) -> Option<(Vec<String>, Vec<String>)> {
        if !self.can_start_tree_drag() || ids.is_empty() || ids.len() > 255 {
            return None;
        }
        let find = |id: &str| self.outliner_groups.iter().find(|g| g.id == id);
        let first = find(&ids[0])?;
        let writable = |g: &crate::api::OutlinerGroup| {
            !g.hidden
                && !g.locked
                && !g.solid_text
                && !self
                    .layers
                    .iter()
                    .any(|l| l.name == g.layer && (!l.visible || l.locked))
        };
        if !ids
            .iter()
            .all(|id| find(id).is_some_and(|g| g.parent == first.parent && writable(g)))
        {
            return None;
        }
        if let Some(id) = target
            && !self.tree_order.branches.contains(id)
        {
            return None;
        }
        if let Some(parent) = &first.parent
            && self
                .outliner_groups
                .iter()
                .filter(|g| g.parent.as_ref() == Some(parent))
                .count()
                <= ids.len()
        {
            return None;
        }
        let path = |first: Option<&str>| {
            let mut at = first;
            let mut result = Vec::new();
            while let Some(id) = at {
                let row = find(id)?;
                if !writable(row) || row.component || result.len() >= 32 {
                    return None;
                }
                result.push(row.id.clone());
                at = row.parent.as_deref();
            }
            result.reverse();
            Some(result)
        };
        let source = path(first.parent.as_deref())?;
        #[cfg(not(target_arch = "wasm32"))]
        if !self.edit_path.is_empty() && self.python_console.edit_ids != source {
            return None;
        }
        Some((source, path(target)?))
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
        if self.busy
            || drag.session != self.session
            || drag.revision.as_deref() != self.modeling.revision()
            || !self.can_drop_groups(&drag.ids, target)
        {
            return;
        }
        let paths = if self.is_native() {
            let Some(paths) = self.tree_drop_paths(&drag.ids, target) else {
                return;
            };
            Some(paths)
        } else {
            None
        };
        ui.painter().rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, chrome::colors(ui).ink),
            egui::StrokeKind::Inside,
        );
        egui::Tooltip::for_enabled(row).at_pointer().show(|ui| {
            ui.label(format!("{} {name}", self.t("Move into", "移入")));
        });
        if row.dnd_release_payload::<GroupDrag>().is_some() {
            let mut command = json!({"op":"group_reparent", "ids":drag.ids, "parent":target});
            if let Some((source, destination)) = paths {
                command["path"] = json!(source);
                command["destination"] = json!(destination);
            }
            self.edit(ui.ctx(), command);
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

    // Mesh owners also use the storage kind "group". Count what the
    // selection tool picked, including children left closed in a mixed pick.
    pub(super) fn multi_selection_text(&self) -> Option<(usize, String)> {
        let part = self.part_selection.as_ref()?;
        let guides = self.selected_guides.len();
        let dimensions = self.annotations.selected_dimensions.len();
        let labels = self.annotations.selected_labels.len();
        if !part.matches(&self.selected)
            || (part.others.is_empty() && guides + dimensions + labels == 0)
        {
            return None;
        }
        let [vertices, edges, faces] = part.counts();
        let mut closed: std::collections::HashSet<_> = part
            .parts()
            .filter(|row| row.closed())
            .map(|row| row.id.as_str())
            .collect();
        let placements = closed.len();
        if placements > 0 {
            for group in &self.outliner_groups {
                if group.component {
                    closed.remove(group.id.as_str());
                }
            }
        }
        let groups = closed.len();
        Some(self.selection_counts_text(
            [vertices, edges, faces],
            groups,
            placements - groups,
            self.hidden_selection.len(),
        ))
    }

    pub(super) fn selection_hint_text(&self) -> Option<String> {
        if self.part_selection.is_some() {
            return self.multi_selection_text().map(|(_, text)| text);
        }
        if self.selected_guides.is_empty()
            && self.annotations.selected_dimensions.is_empty()
            && self.annotations.selected_labels.is_empty()
        {
            return None;
        }
        let objects = self.selected.len() + self.hidden_selection.len();
        Some(self.selection_counts_text([0; 3], 0, 0, objects).1)
    }

    fn selection_counts_text(
        &self,
        [vertices, edges, faces]: [usize; 3],
        groups: usize,
        instances: usize,
        objects: usize,
    ) -> (usize, String) {
        let guides = self.selected_guides.len();
        let dimensions = self.annotations.selected_dimensions.len();
        let labels = self.annotations.selected_labels.len();
        let counts = [
            (objects, "个对象", "object", "objects"),
            (vertices, "个点", "vertex", "vertices"),
            (edges, "条边", "edge", "edges"),
            (faces, "个面", "face", "faces"),
            (groups, "个组", "group", "groups"),
            (guides, "个辅助对象", "guide", "guides"),
            (dimensions, "个尺寸", "dimension", "dimensions"),
            (labels, "条引线文字", "label", "labels"),
            (
                instances,
                "个组件实例",
                "component instance",
                "component instances",
            ),
        ];
        let text = counts
            .iter()
            .filter(|(n, ..)| *n > 0)
            .map(|&(n, zh, one, many)| {
                let label = if self.chinese {
                    zh
                } else if n == 1 {
                    one
                } else {
                    many
                };
                format!("{n} {label}")
            })
            .collect::<Vec<_>>()
            .join(" · ");
        (counts.iter().map(|row| row.0).sum(), text)
    }

    fn entity_info(&mut self, ui: &mut Ui) {
        let curve = self.has_curve_properties();
        let moving_guides = matches!(self.gesture, super::Gesture::MoveGuide { .. });
        let guides = moving_guides || !self.selected_guides.is_empty();
        let labels = self.annotations.selected_labels.len();
        let dimensions = self.annotations.selected_dimensions.len();
        let multi = self.multi_selection_text();
        let selected = self.inspector_selection();
        let mixed_aids = [selected.objects, self.selected_guides.len(), dimensions, labels]
            .into_iter()
            .filter(|&count| count > 0)
            .count()
            > 1;
        let multiple_properties =
            selected.objects > 1 || dimensions > 0 || labels > 0 || guides || multi.is_some();
        // The outliner already shows the total. Reserve the second heading
        // for details not described by the rows below.
        let count = if multi.is_some() || mixed_aids {
            None
        } else if dimensions > 0 || labels > 0 {
            Some(self.selection_counts_text([0; 3], 0, 0, 0).1)
        } else if guides {
            Some(format!(
                "{} · {}",
                self.t("Guides", "辅助对象"),
                self.selected_guides.len().max(1)
            ))
        } else if curve {
            Some(self.t("1 curve selected", "已选中 1 条曲线").to_owned())
        } else {
            None
        };
        let plane = self.annotations.selected_plane_info();
        #[cfg(not(target_arch = "wasm32"))]
        let has_reference = !self.reference_selection().is_empty();
        #[cfg(target_arch = "wasm32")]
        let has_reference = false;
        let prefer_palette = !has_reference && plane.is_none() && !guides
            && labels == 0
            && (compact_outliner(ui) || short_outliner(ui))
            && !self.materials.is_empty()
            && !curve
            && self.tool != Tool::Move
            && (selected.objects == 0 || {
                let mut objects = self.selected.iter().chain(&self.hidden_selection)
                    .filter_map(|id| self.selection_objects(id).next());
                objects.next().is_some_and(|o| o.kind == "group") && objects.next().is_none()
            });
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.reference_selection().len() > 1 {
            field(ui, self.t("Images", "参考图片"), &self.reference_selection().len().to_string());
            self.picture_layer_field(ui);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(image) = self.current_reference().cloned() {
            field(ui, self.t("Image", "参考图片"), &image.material);
            self.picture_layer_field(ui);
            use super::reference_image::Property;
            let allowed = self.can_edit_reference_property(&image);
            let [w,h] = image.size.map(|m| self.reference_dimension(m));
            let size = value_field(ui, self.t("Image size", "图片尺寸"), &format!("{w} × {h}"), None, allowed);
            #[cfg(feature = "qa-benchmark")]
            if ui.clip_rect().contains(size.rect.center()) {
                ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-entity-size"), size.rect.center()));
            }
            if size.clicked() {
                self.edit_reference_property(image.clone(), Property::Size);
            }
            let percent = format!("{}%", image.opacity);
            let opacity = value_field(ui, self.t("Opacity", "不透明度"), &percent, None, allowed);
            #[cfg(feature = "qa-benchmark")]
            if ui.clip_rect().contains(opacity.rect.center()) {
                ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-entity-opacity"), opacity.rect.center()));
            }
            if opacity.clicked() {
                self.edit_reference_property(image, Property::Opacity);
            }
            return;
        }
        if let Some((name,symbol,active,frame))=plane {
            field(ui,self.t("Section plane","剖面"),name);
            field(ui,self.t("Symbol","符号"),symbol);
            field(ui,self.t("Active cut","剖切"),if active {self.t("On","开启")} else {self.t("Off","关闭")});
            field(ui,self.t("Frame","剖面框"),if frame {self.t("Visible","显示")} else {self.t("Hidden","隐藏")});
            return;
        }
        let ids: Vec<_> = self.selected.iter().chain(&self.hidden_selection).cloned().collect();
        let local = self.local_selection();
        // Allow a full line for long translated selections before the first
        // control. A local pick describes the actual geometry, not its owner.
        let summary = if local {
            multi.or_else(|| self.part_selection.as_ref().map(|p| {
                self.selection_counts_text(p.counts(), 0, 0, 0)
            }))
        } else if mixed_aids {
            Some(multi.unwrap_or_else(|| self.selection_counts_text([0; 3], 0, 0, ids.len())))
        } else {
            None
        };
        let gap = 14.;
        if let Some((_, text)) = summary {
            ui.add_space(6.);
            ui.add(egui::Label::new(text).wrap());
            ui.add_space(gap);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && (local || guides || self.has_selected_annotations())
            && self.enabled(Action::AssignLayer, ui.ctx())
        {
            self.local_layer_field(ui);
            if guides || self.has_selected_annotations() {
                ui.add_space(gap);
            }
        }
        if self.copying_with_annotations() {
            ui.weak(self.t(
                "Dimensions and labels stay in place.",
                "尺寸和引线文字留在原位。",
            ));
        } else if self.tool == Tool::Rotate && self.has_selected_annotations() {
            ui.weak(self.t(
                "Dimension endpoints follow bound vertices. Labels stay in place.",
                "尺寸端点跟随绑定顶点，引线文字留在原位。",
            ));
        } else if labels > 0 {
            ui.weak(self.t(
                "Text moves with the selection. Anchors stay fixed. Review all targets before deleting.",
                "文字端随选区移动，锚点不动。删除前请核对全部目标。",
            ));
        } else if guides && !ids.is_empty() {
            ui.weak(self.t(
                "Press Ctrl during Move to copy. Review the entire selection before deleting.",
                "移动时按 Ctrl 切换复制。删除前请核对整个选区。",
            ));
        }
        if labels > 0 {
            if moving_guides || matches!(self.gesture, super::Gesture::Move { .. }) {
                self.move_fields(ui);
                return;
            }
            if !local {
                return;
            }
        } else if guides && !ids.is_empty() {
            if !local {
                if matches!(self.gesture, super::Gesture::Move { .. }) {
                    self.move_fields(ui);
                }
                return;
            }
        } else if guides {
            if moving_guides {
                self.move_fields(ui);
            } else {
                ui.weak(self.t(
                    "Press Ctrl while moving or rotating guides to toggle copy.",
                    "移动或旋转辅助对象时，按 Ctrl 切换复制。",
                ));
            }
            return;
        }
        if local {
            if matches!(self.gesture, super::Gesture::MoveLinked { .. }) {
                self.move_fields(ui);
            } else if matches!(self.gesture, super::Gesture::MoveBoundary { .. }) {
                ui.add_space(gap);
                ui.weak(self.t(
                    "Enter the distance in the status bar.",
                    "请在状态栏输入移动距离。",
                ));
            } else if let [id] = ids.as_slice() {
                ui.add_space(gap);
                if self.tool != Tool::Rotate || !self.has_selected_annotations() {
                    let key = self.shortcuts.first_label(Action::Tool(Tool::Move), ui.ctx());
                    if key.is_empty() {
                        ui.weak(self.t("Use Move to adjust the selection.", "使用移动工具调整所选几何。"));
                    } else if self.chinese {
                        ui.weak(format!("按 {key} 联动移动所选几何。"));
                    } else {
                        ui.weak(format!("Press {key} to move the selected geometry."));
                    }
                    ui.add_space(gap * 0.5);
                }
                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(self.t("Select whole object", "选择整个对象"))
                            .min_size(Vec2::new(0., 34.))
                            .stroke(Stroke::new(1.0_f32, chrome::colors(ui).line)),
                    )
                    .clicked()
                {
                    self.set_tool(Tool::Select);
                    self.select([id.clone()], egui::Modifiers::NONE);
                }
            }
            return;
        }
        if curve {
            self.curve_properties(ui);
            return;
        }
        // Picking every edge and face of one object may still expose its
        // single-object properties, regardless of the number in the header.
        if multiple_properties {
            if ids.iter().all(|id| self.selection_objects(id).next().is_some()) {
                self.selection_properties(ui, &ids);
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
                field(ui, self.t("Name", "名称"), &group.name);
                field(ui, self.t("Layer", "图层"), &group.layer);
                field(
                    ui,
                    self.t("Material", "材质"),
                    group
                        .material
                        .as_deref()
                        .unwrap_or(self.t("Default", "默认")),
                );
                return;
            }
            ui.label(
                RichText::new(if self.selected.is_empty() {
                    self.t("Nothing selected", "未选择任何对象")
                } else {
                    self.t("Edge", "边")
                })
                .color(chrome::colors(ui).muted),
            );
            return;
        };
        let id = object.id.clone();
        let editable = object.editable || object.hidden;
        let opening_in_menu = object.kind == "group" && !object.hidden && self.selected.len() == 1;
        ui.add_space(4.0);
        field(ui, self.t("Name", "名称"), &object.name);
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
                field(ui, label, &value);
            }
        }
        if editable {
            self.selection_properties(ui, &[id]);
        } else {
            field(ui, self.t("Layer", "图层"), &object.layer);
        }
        if !opening_in_menu {
            self.opening_property(ui);
        }
        if self.tool == Tool::Move {
            self.move_fields(ui);
        }
    }

    fn material_choices(&self, ui: &mut Ui, value: &mut Option<Option<String>>) {
        ui.set_min_width(160.);
        egui::ScrollArea::vertical()
            .max_height(chrome::menu_list_height(220.0))
            .show(ui, |ui| {
                let default = self.t("Default", "默认");
                for choice in std::iter::once(None).chain(self.materials.iter().map(Some)) {
                    let item = chrome::combo_option(
                        ui,
                        value,
                        Some(choice.map(|m| m.name.clone())),
                        choice.map_or(default, |m| m.name.as_str()),
                    );
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    if ui.is_rect_visible(item.rect) {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(format!(
                                    "qa-paint-option-{}",
                                    choice.map_or("", |m| m.name.as_str())
                                )),
                                item.rect.center(),
                            )
                        });
                    }
                    if item.clicked() {
                        ui.close();
                    }
                }
            });
    }

    fn paint_objects(&mut self, ctx: &Context, ids: &[String], name: Option<String>) {
        let op = if name.is_some() {
            "apply_material"
        } else {
            "clear_material"
        };
        self.edit(ctx, json!({"op":op, "ids":ids, "material":name}));
    }

    fn row_paint(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        id: &str,
        member: bool,
        writable: bool,
        current: Option<&str>,
    ) {
        let enabled = writable
            && !self.busy
            && self.tool == Tool::Select
            && (!member
                || (!self.local_selection()
                    && self.hidden_selection.is_empty()
                    && self.selected_guides.is_empty()));
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(area, ui.id().with("row-paint"), Sense::click())
            })
            .inner;
        let label = format!(
            "{} · {}",
            self.t("Material", "材质"),
            current.unwrap_or(self.t("Default", "默认"))
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, enabled, &label));
        let response = response.on_hover_text(label);
        chrome::paint_control(ui, &response, area, false);
        let chip = Rect::from_center_size(area.center(), Vec2::splat(15.));
        if let Some(m) = current.and_then(|name| self.materials.iter().find(|m| m.name == name)) {
            ui.painter().rect_filled(chip, 2, material_color(m));
        } else {
            ui.painter().line_segment(
                [chip.left_bottom(), chip.right_top()],
                Stroke::new(1_f32, chrome::colors(ui).muted),
            );
        }
        ui.painter().rect_stroke(
            chip,
            2,
            Stroke::new(1_f32, if enabled { chrome::colors(ui).muted } else { chrome::colors(ui).field_edge }),
            egui::StrokeKind::Inside,
        );
        #[cfg(any(test, feature = "qa-benchmark"))]
        if ui.is_rect_visible(area) && enabled {
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new(format!("qa-tree-paint-{id}")), area.center())
            });
        }
        if !enabled {
            return;
        }
        chrome::menu(&response).show(|ui| {
            let ids = if member {
                self.selected.clone()
            } else {
                vec![id.to_owned()]
            };
            let mut previous = Some(current.map(str::to_owned));
            let targets: std::collections::HashSet<_> = ids.iter().collect();
            let mut count = 0;
            for row in self.objects.iter().filter(|o| targets.contains(&o.id)) {
                if !row.editable || row.hidden || row.locked {
                    ui.close();
                    return;
                }
                count += 1;
                if row.material.as_deref() != current {
                    previous = None;
                }
            }
            if count != ids.len() {
                ui.close();
                return;
            }
            let mut value = previous.clone();
            self.material_choices(ui, &mut value);
            if value != previous
                && let Some(paint) = value
            {
                self.paint_objects(ui.ctx(), &ids, paint);
            }
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn picture_layer_field(&mut self, ui: &mut Ui) {
        let pictures = self.reference_selection();
        let Some(first) = pictures.first() else { return };
        let current = pictures.iter().all(|p| p.layer == first.layer).then(|| first.layer.clone());
        if !self.enabled(Action::AssignLayer, ui.ctx()) {
            let name = current.as_deref().unwrap_or(self.t("Mixed", "混合"));
            field(ui, self.t("Layer", "图层"), name);
            return;
        }
        let mut id = ui.make_persistent_id(("picture_layer", &self.session, self.modeling.revision()));
        for picture in pictures {
            id = id.with(&picture.material);
        }
        self.selection_layer_combo(ui, id, current);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn local_layer_field(&mut self, ui: &mut Ui) {
        // Show the assigned layer on each original element. An untagged
        // element can inherit a different display layer from its owner.
        let mut current: Option<String> = None;
        let mut mixed = false;
        let mut include = |name: &str| match &current {
            Some(first) => mixed |= first != name,
            None => current = Some(name.to_owned()),
        };
        // Entering a different group need not change the document revision.
        let mut id = ui.make_persistent_id((
            "local_layer", &self.session, self.modeling.revision(), &self.python_console.edit_ids,
        ));
        id = id.with((&self.annotations.selected_dimensions, &self.annotations.selected_labels));
        for index in self.selected_guides.keys() {
            id = id.with(index);
        }
        if !self.annotations.visit_selected_layers(&mut include)
            || !self.viewport.visit_guide_layers(&self.selected_guides, &mut include)
        {
            return;
        }
        if self.part_selection.is_none() {
            id = id.with(&self.selected);
            for owner in &self.selected {
                let Some(obj) = self.layer_owner(owner) else { return };
                include(&obj.layer);
            }
        }
        for p in self.part_selection.iter().flat_map(|pick| pick.parts()) {
            id = id.with((&p.id, p.whole, &p.edges, &p.faces));
            if p.whole {
                let Some(obj) = self.layer_owner(&p.id) else { return };
                include(&obj.layer);
            } else {
                let Some(src) = self.viewport.copy_source(&p.id) else { return };
                for &i in &p.edges {
                    include(src.edge_attributes(i).and_then(|r| r.layer.as_deref())
                        .unwrap_or(formo_api::DEFAULT_LAYER));
                }
                for &i in &p.faces {
                    include(src.face_attributes(i).and_then(|r| r.layer.as_deref())
                        .unwrap_or(formo_api::DEFAULT_LAYER));
                }
            }
        }
        if mixed {
            current = None;
        }
        self.selection_layer_combo(ui, id, current);
    }

    fn entity_layer_picker(
        &self, ui: &mut Ui, id: egui::Id, selected: &mut Option<String>, mixed: &str,
    ) {
        // Layers can differ only in the suffix. Reveal it even for locked rows.
        let hint = |ui: &Ui, row: egui::Response, name: &str, inset: f32| {
            if row.contains_pointer() {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let width = ui.painter().layout_no_wrap(name.to_owned(), font, ui.visuals().text_color()).size().x;
                if width + inset > row.rect.width() {
                    row.on_hover_text(name).on_disabled_hover_text(name);
                }
            }
        };
        let picker = chrome::combo_box(id)
            .width(ui.available_width())
            .truncate()
            .selected_text(selected.as_deref().unwrap_or(mixed))
            .show_ui(ui, |ui| {
                for choice in &self.layers {
                    ui.add_enabled_ui(choice.visible && !choice.locked, |ui| {
                        let row = chrome::combo_option(
                            ui, selected, Some(choice.name.clone()), &choice.name,
                        );
                        hint(ui, row, &choice.name, 2. * chrome::SELECTION_LABEL_INSET);
                    });
                }
            });
        if let Some(name) = selected {
            let spacing = ui.spacing();
            let inset = 2. * spacing.button_padding.x + spacing.icon_width + spacing.icon_spacing;
            hint(ui, picker.response, name, inset);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn selection_layer_combo(&mut self, ui: &mut Ui, id: egui::Id, current: Option<String>) {
        let mut selected = current.clone();
        // A changed pick closes an open combo before it can target another selection.
        entity_combo_row(ui, self.t("Layer", "图层"), |ui| {
            self.entity_layer_picker(ui, id, &mut selected, self.t("Mixed", "混合"));
        });
        if selected != current && let Some(layer) = selected {
            self.edit(ui.ctx(), json!({"op":"object_layer", "ids":self.selected, "layer":layer}));
        }
    }

    fn selection_properties(&mut self, ui: &mut Ui, ids: &[String]) {
        let mut objects = ids.iter().filter_map(|id| self.selection_objects(id).next());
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
        if (!summary || self.is_native() && !self.edit_path.is_empty())
            && !(self.is_native() && self.has_selected_annotations())
        {
            let assign = writable && self.enabled(Action::AssignLayer, ui.ctx());
            let layer_id = ui.make_persistent_id((
                "selection_layer", &self.session, self.modeling.revision(), ids,
            ));
            #[cfg(not(target_arch = "wasm32"))]
            let layer_id = layer_id.with(&self.python_console.edit_ids);
            entity_combo_row(ui, self.t("Layer", "图层"), |ui| {
                ui.add_enabled_ui(assign, |ui| {
                    self.entity_layer_picker(ui, layer_id, &mut layer, mixed);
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
        let enabled = writable && !self.busy && !self.materials.is_empty() && self.edit_instances.is_none();
        let response = value_field(ui, label, name, paint, enabled);
        if enabled {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::ComboBox,
                    true,
                    format!("{label} {name}"),
                )
            });
            chrome::menu(&response).show(|ui| {
                self.material_choices(ui, &mut material);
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
            entity_combo_row(ui, self.t("Visibility", "可见性"), |ui| {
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
            && let Some(name) = material
        {
            self.paint_objects(ui.ctx(),ids,name);
        } else if visible != previous_visibility
            && let Some(visible) = visible
        {
            self.set_outliner_visibility(ui.ctx(), ids, visible);
        }
    }

    pub(super) fn can_apply_move_fields(&self) -> bool {
        self.tool == Tool::Move
            && self.hidden_selection.is_empty()
            && (!self.selected.is_empty()
                || self.local_selection()
                || matches!(self.gesture, super::Gesture::Move { .. }))
    }

    fn move_fields(&mut self, ui: &mut Ui) {
        if !self.can_apply_move_fields() {
            if let Some(hint) = self.hidden_motion_hint() {
                ui.weak(hint);
            }
            return;
        }
        ui.add_space(6.0);
        let zero = self.units.length(0.0);
        let colors = chrome::colors(ui);
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(12., 6.);
            ui.columns(3, |columns| {
                for ((column, axis), value) in columns
                    .iter_mut()
                    .zip(["X", "Y", "Z"])
                    .zip(&mut self.units.move_input)
                {
                    let label = column.label(RichText::new(axis).size(13.).color(colors.muted));
                    let field = egui::TextEdit::singleline(value)
                        .hint_text(&zero)
                        .min_size(Vec2::new(0., 34.))
                        .vertical_align(Align::Center)
                        .show(column);
                    let response = field.response.labelled_by(label.id);
                    if field.galley.size().x > field.text_clip_rect.width() {
                        response.on_hover_text(value.as_str());
                    }
                }
            });
        });
        ui.add_space(12.);
        let action = if self.alternate_mode {
            self.t("Apply copy", "应用复制")
        } else {
            self.t("Apply move", "应用移动")
        };
        if ui
            .add_enabled(
                !self.busy,
                egui::Button::new(action)
                    .min_size(Vec2::new(ui.available_width(), 34.))
                    .stroke(Stroke::new(1.0_f32, colors.splitter)),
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
                    self.selection_objects(id)
                        .next()
                        .and_then(|object| object.material.as_deref())
                });
            objects
                .next()
                .flatten()
                .filter(|name| objects.all(|other| other == Some(*name)))
        }
        .map(str::to_owned);
        let mut chosen = None;
        let show_palette = !self.materials.is_empty() || self.tool == Tool::Paint;
        if show_palette {
            ui.add_space(10.);
        }
        if self.is_native() && show_palette {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12., 8.);
                ui.spacing_mut().interact_size.y = 34.;
                ui.spacing_mut().button_padding.x = 9.;
                ui.spacing_mut().icon_spacing = 8.;
                let edges = self.t("Edges only", "仅边线");
                if ui
                    .selectable_label(
                        self.tool == Tool::Paint
                            && self.paint_default
                            && self.paint_material.is_none(),
                        self.t("Default", "默认材质"),
                    )
                    .clicked()
                {
                    self.set_tool(Tool::Paint);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.paint_sample = None;
                    }
                    self.paint_default = true;
                    self.paint_material = None;
                }
                let sample = ui.selectable_label(
                    self.paint_sample_armed,
                    self.t("Eyedropper", "吸管"),
                ).on_hover_text(self.t(
                    "Sample once (Alt). Hold Alt to take several samples.",
                    "单次取样（Alt）。按住 Alt 可连续取样。",
                ));
                #[cfg(feature = "qa-benchmark")]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-paint-sample"), sample.rect.center()));
                if sample.clicked() {
                    let arm = !self.paint_sample_armed;
                    self.set_tool(Tool::Paint);
                    self.paint_sample_armed = arm;
                }
                if ui.checkbox(&mut self.paint_edges, edges).changed() {
                    self.set_tool(Tool::Paint);
                }
            });
            ui.add_space(14.);
        }
        if self.materials.is_empty() {
            // Keep the empty state and its action together. The text can
            // wrap on narrow panels without pushing the action off-screen.
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 34.),
                egui::Layout::right_to_left(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    ui.spacing_mut().button_padding.x = 8.;
                    let library = egui::Button::new(action.label(self))
                        .min_size(Vec2::new(0., 34.))
                        .frame_when_inactive(false);
                    if ui.add_enabled(self.enabled(action, ui.ctx()), library).clicked() {
                        self.run(ui.ctx(), action);
                    }
                    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                        let empty = self.t("No materials yet", "暂无材质");
                        ui.add(egui::Label::new(RichText::new(empty).color(chrome::colors(ui).muted)).wrap());
                    });
                },
            );
            return;
        }
        let cell_width = (ui.available_width() / 4.0).max(60.0);
        egui::ScrollArea::horizontal()
            .id_salt("material_palette")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for i in 0..self.materials.len() {
                        let active = active_material.as_ref() == Some(&self.materials[i].name);
                        if swatch(ui, self, i, active, cell_width) {
                            chosen = Some(self.materials[i].name.clone());
                        }
                    }
                });
            });
        if let Some(material) = chosen {
            self.set_tool(Tool::Paint);
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.paint_sample = None;
            }
            self.paint_default = false;
            self.paint_material = Some(material);
        }
    }
}

fn panel_row(ui: &mut Ui, label: &str, selected: bool, pencil: bool, draggable: bool) -> (egui::Response, Rect) {
    let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 35.0));
    let name_area = if pencil {
        rect.with_min_x(rect.left() + 28.)
    } else {
        rect
    };
    (row_response(ui, name_area, label, selected, 84.0, draggable), rect)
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

// egui draws the supplied characters from left to right. Only reorder the
// painted label and tooltip. Editing, filtering and accessibility need source text.
fn outliner_display_name(name: &str) -> std::borrow::Cow<'_, str> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use unicode_bidi::{BidiClass, ParagraphBidiInfo, bidi_class};
        if name.chars().any(|c| {
            matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::RLO)
        }) {
            return ParagraphBidiInfo::new(name, None).reorder_line(0..name.len());
        }
    }
    std::borrow::Cow::Borrowed(name)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn inspector_multiselect_keeps_row_order_and_tracks_replaced_objects() {
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, String::new()).unwrap();
    let row = |id: &str, kind: &str, hidden: bool| {
        serde_json::from_value::<crate::api::Object>(json!({
            "id": id, "name": id, "kind": kind, "layer": "Default",
            "hidden": hidden, "locked": false, "editable": !hidden,
        })).unwrap()
    };
    app.objects = vec![row("a", "group", false), row("b", "group", true)];
    app.selected = vec!["a".into()];
    app.hidden_selection = vec!["b".into()];
    assert!(app.selection_objects("b").next().unwrap().hidden);
    assert!(app.layer_owner_rows.get().is_none());

    app.native = Some(crate::native::Projects::default());
    assert!(app.selection_objects("b").next().unwrap().hidden);
    assert!(app.selection_objects("missing").next().is_none());
    assert!(app.layer_owner_rows.get().is_some());
    app.apply_snapshot(crate::api::Snapshot {
        session: "rows".into(),
        objects: Some(vec![row("b", "group", false), row("a", "group", false)]),
        ..Default::default()
    }, Update::Opened, None);
    app.selected = vec!["a".into(), "b".into()];
    app.busy = false;
    assert!(!app.selection_objects("b").next().unwrap().hidden);
    assert!(app.can_lock_outliner_rows(&ctx));

    // Placement updates retain the row indices, but replace the row values.
    app.apply_snapshot(crate::api::Snapshot {
        session: "rows".into(),
        placement_only: true,
        objects: Some(vec![row("b", "group", true)]),
        ..Default::default()
    }, Update::Edited { select_result: false, line: false }, None);
    assert!(app.layer_owner_rows.get().is_some());
    app.selected = vec!["a".into()];
    app.hidden_selection = vec!["b".into()];
    assert!(app.selection_objects("b").next().unwrap().hidden);
    assert!(!app.selection_objects("a").next().unwrap().hidden);

    // On duplicate IDs the inspector uses the first row, while the lock
    // control checks whether any matching row is a group.
    app.apply_snapshot(crate::api::Snapshot {
        session: "rows".into(),
        objects: Some(vec![row("a", "face", false), row("a", "group", false)]),
        ..Default::default()
    }, Update::Opened, None);
    app.selected = vec!["a".into(), "a".into()];
    assert_eq!(app.selection_objects("a").next().unwrap().kind, "face");
    assert!(app.can_lock_outliner_rows(&ctx));
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn paint_palette_loads_a_partial_tile_on_scroll_and_keeps_the_last_button_clickable() {
    use crate::native::{Job, Projects};
    use egui::scroll_area::State;
    use formo_api::{Action, Request, Step, TextureImage};

    let projects = Projects::default();
    let blank = projects.run(Job::New).unwrap();
    let mut request = Request::new(Action::Apply);
    request.base = blank.revision;
    request.steps.push(Step::DefineMaterial {
        name: "Tile".into(),
        rgb: [255; 3],
    });
    request.steps.push(Step::SetMaterialTexture {
        name: "Tile".into(),
        image: Some(TextureImage {
            pixels: [2, 1],
            metres: [1., 0.5],
            rgba: "/wAA/wD/AP8=".into(),
        }),
    });
    let view = projects
        .run(Job::Command {
            session: blank.session,
            request,
        })
        .unwrap();
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.native = Some(projects);
    app.session = Some(view.session);
    app.busy = false;
    app.materials = (0..11)
        .map(|i| Material {
            name: format!("Paint {i}"),
            color: [32, 40, 48, 255],
            texture: None,
        })
        .collect();
    app.materials.push(
        view.materials
            .into_iter()
            .find(|m| m.name == "Tile")
            .unwrap(),
    );

    let mut draw = |offset: f32, events| {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(320., 400.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    assert_eq!(ui.available_width(), 320.);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let id = ui.make_persistent_id(egui::Id::new("material_palette"));
                    let mut state = State::load(ctx, id).unwrap_or_default();
                    state.offset.x = offset;
                    state.store(ctx, id);
                    app.materials(ui);
                    assert_eq!(State::load(ctx, id).unwrap().offset.x, offset);
                });
        })
    };
    let uploads = |frame: &egui::FullOutput| {
        frame
            .textures_delta
            .set
            .iter()
            .filter(|(_, delta)| delta.image.size() == [2, 1])
            .count()
    };
    assert_eq!(uploads(&draw(0., vec![])), 0);
    // Four 80-point buttons fit. Reveal half the last one, then all of it.
    assert_eq!(uploads(&draw(600., vec![])), 1);
    let end = draw(640., vec![]);
    assert_eq!(uploads(&end), 0);
    let pos = end
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text() == "Tile" => {
                Some(text.pos + text.galley.size() * 0.5 - Vec2::Y * 44.)
            }
            _ => None,
        })
        .unwrap();
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    draw(640., vec![egui::Event::PointerMoved(pos), click(true)]);
    draw(640., vec![click(false)]);
    assert!(app.tool == Tool::Paint);
    assert_eq!(app.paint_material.as_deref(), Some("Tile"));
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn inspector_search_preserves_focus_id_size_and_theme() {
    let ctx = Context::default();
    let id = egui::Id::new(("outliner-search", "document"));
    let mut query = String::new();
    for theme in [egui::ThemePreference::Dark, egui::ThemePreference::Light] {
        ctx.set_theme(theme);
        let size = Vec2::new(142.0, 32.0);
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let field = search_input(
                    ui,
                    egui::TextEdit::singleline(&mut query).id(id),
                    "Search objects…",
                    size,
                    Some(egui::Image::new((egui::TextureId::default(), Vec2::splat(16.0)))),
                );
                assert_eq!(field.id, id);
                assert_eq!(field.rect.size(), size);
            });
        });
        let colors = chrome::context_colors(&ctx);
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect)
                if rect.rect.size() == size
                    && rect.fill == colors.field
                    && rect.stroke.color == colors.field_edge)
        }));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn camera_sections_keep_independent_state_and_full_width() {
    use egui::collapsing_header::CollapsingState;

    let ctx = Context::default();
    chrome::setup(&ctx);
    let title = "Angle, roll and shift";
    for first in [true, false] {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(262.0);
                let width = ui.available_width();
                if first {
                    let id = ui.make_persistent_id(title);
                    CollapsingState::load_with_default_open(ctx, id, true).store(ctx);
                }
                let mut open = Vec::new();
                for section in ["Position", title, "Clipping"] {
                    settings_section(ui, section, |ui| {
                        assert_eq!(ui.available_width(), width);
                        open.push(section);
                        ui.label("Horizontal shift");
                    });
                }
                assert_eq!(open, [title]);
            });
        });
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn inspector_selection_labels_fit_compact_headers_and_distinguish_objects() {
    let rows = InspectorSelection {
        items: 15,
        objects: 4,
    };
    assert_eq!(rows.label(true, true), "已选 15 项 · 涉及 4 个对象");
    assert_eq!(rows.label(false, true), "15 selected · 4 objects");
    assert_eq!(rows.label(true, false), "已选 15 项");
    assert_eq!(rows.label(false, false), "15 selected");
    let one = InspectorSelection {
        items: 5,
        objects: 1,
    };
    assert_eq!(one.label(false, true), "5 selected · 1 object");
    for objects in [0, 2] {
        let selection = InspectorSelection { items: 2, objects };
        assert_eq!(selection.label(true, true), "已选 2 项");
        assert_eq!(selection.label(false, true), "2 selected");
    }
}

#[cfg(all(
    test,
    not(target_arch = "wasm32"),
    feature = "standalone",
    feature = "qa-benchmark"
))]
#[test]
fn inspector_selection_counts_real_mesh_rows_instances_and_aids() {
    use crate::native::{Job, Projects};
    use formo_api::{Element, ElementKind};
    use formo_core::model::CopiedSelection;

    let cc = eframe::CreationContext::_new_kittest(Context::default());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    let projects = Projects::default();
    let scene = projects.run(Job::New).unwrap();
    let request = serde_json::from_value(json!({
        "version":1,"action":"apply","unit":"m","base":scene.revision,
        "steps":[
            {"op":"rectangle","size":[1,1]},
            {"op":"rectangle","size":[1,1],"origin":[2,0,0]},
            {"op":"rectangle","size":[1,1],"origin":[4,0,0]},
            {"op":"rectangle","size":[1,1],"origin":[6,0,0]},
            {"op":"rectangle","size":[1,1],"origin":[8,0,0],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[10,0,0]},
            {"op":"add_guide","point":[0,1,0]}
        ]
    }))
    .unwrap();
    let snapshot = projects
        .run(Job::Command {
            session: scene.session,
            request,
        })
        .unwrap();
    app.native = Some(projects);
    app.apply_snapshot(snapshot, Update::Opened, None);
    let ids: Vec<_> = app.objects.iter().map(|o| o.id.clone()).collect();
    assert_eq!(ids.len(), 6);
    // Four faces with eleven picked edges and four different owners.
    let mut rows = CopiedSelection::default();
    for (i, id) in ids[..4].iter().enumerate() {
        let mut local = vec![Element {
            kind: ElementKind::Face,
            index: 0,
        }];
        for index in 0..if i == 0 { 2 } else { 3 } {
            local.push(Element {
                kind: ElementKind::Edge,
                index,
            });
        }
        rows.parts.insert(id.clone(), local);
    }
    for (expected, whole) in [(15, vec![]), (17, ids[4..].to_vec())] {
        let parts = app
            .viewport
            .copied_parts(CopiedSelection {
                whole,
                parts: rows.parts.clone(),
            })
            .unwrap();
        app.selected = parts.ids();
        app.part_selection = Some(parts);
        let totals = app.inspector_selection();
        assert_eq!(totals.objects, app.selected.len());
        assert_eq!(totals.items, expected);
        assert_eq!(app.multi_selection_text().unwrap().0, totals.items);
    }
    app.selected_guides = app.viewport.select_guide_rows(|_| true);
    app.annotations.selected_dimensions = vec![0, 1];
    app.annotations.selected_labels = vec![0];
    assert_eq!(
        app.inspector_selection(),
        InspectorSelection {
            items: 21,
            objects: 6
        }
    );
    assert_eq!(app.multi_selection_text().unwrap().0, 21);
    // A stale partial selection cannot contribute to a new outliner pick.
    app.selected = ids[..1].to_vec();
    app.hidden_selection = ids[1..2].to_vec();
    assert_eq!(
        app.inspector_selection(),
        InspectorSelection {
            items: 6,
            objects: 2
        }
    );
    app.selected.clear();
    app.hidden_selection.clear();
    assert_eq!(
        app.inspector_selection(),
        InspectorSelection {
            items: 4,
            objects: 0
        }
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn outliner_mixed_sign_shows_visual_order_without_renaming_letters() {
    let name = "A \u{05d0}\u{05d1} 12 方";
    assert_eq!(outliner_display_name(name), "A 12 \u{05d1}\u{05d0} 方");
    assert!(matches!(outliner_display_name("Wall 墙"), std::borrow::Cow::Borrowed(_)));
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
    if ui.is_rect_visible(rect) {
        chrome::paint_control(ui, &response, rect, selected);
    }
    chrome::reveal_on_focus(ui, &response);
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

pub(super) fn row_label(ui: &Ui, rect: Rect, label: &str, offset: f32, font: FontId, color: Color32) {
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

// Keep the same baseline and value column for measurements and editable properties.
// A short inspector scrolls as a whole instead of squeezing the measurements.
fn entity_row(ui: &mut Ui, label: &str) -> (egui::Id, Rect, FontId) {
    let (id, row) = ui.allocate_space(Vec2::new(ui.available_width(), 41.));
    let start = row.left() + (row.width() * 0.39).round();
    let font = FontId::proportional(if compact_outliner(ui) { 16. } else { 17. });
    let colors = chrome::colors(ui);
    row_label(ui, row.with_max_x(start - 4.), label, 6., font.clone(), colors.ink);
    (id, row.with_min_x(start), font)
}

fn entity_combo_row(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
    let (_, area, _) = entity_row(ui, label);
    let mut cell = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(area)
            .layout(egui::Layout::left_to_right(Align::Center)),
    );
    cell.spacing_mut().interact_size.y = area.height() - 2.;
    contents(&mut cell);
    value_rule(ui, area);
}

fn value_rule(ui: &Ui, area: Rect) {
    ui.painter().hline(
        area.x_range(),
        area.bottom() - 0.5,
        Stroke::new(1.0_f32, chrome::colors(ui).field_edge),
    );
}

fn field(ui: &mut Ui, label: &str, value: &str) -> egui::Response {
    value_field(ui, label, value, None, false)
}

fn value_field(
    ui: &mut Ui,
    label: &str,
    value: &str,
    paint: Option<&Material>,
    dropdown: bool,
) -> egui::Response {
    let (id, area, font) = entity_row(ui, label);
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
            chrome::colors(ui).ink,
            Stroke::NONE,
        ));
    }
    let painter = ui.painter();
    let anchor = area.left_center() + Vec2::new(7., 0.);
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
    row_label(ui, text_area, value, 7. + icon_offset, font, chrome::colors(ui).ink);
    value_rule(ui, area);
    response.on_hover_text(value)
}

fn material_color(material: &Material) -> Color32 {
    let [r, g, b, a] = material.color;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn swatch(
    ui: &mut Ui,
    app: &mut Workbench,
    index: usize,
    active: bool,
    width: f32,
) -> bool {
    // Keep every button in the scroll layout and keyboard focus order.
    let enabled = app.session.is_some() && !app.busy;
    let name = &app.materials[index].name;
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .frame(false)
            .min_size(Vec2::new(width, 94.0)),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, active, name)
    });
    let response = response.on_hover_text(name);
    if !ui.is_rect_visible(response.rect) {
        return response.clicked();
    }
    let tile = Rect::from_center_size(
        egui::pos2(response.rect.center().x, response.rect.top() + 28.0),
        Vec2::splat(56.0),
    );
    // The caption alone can be visible at the top of the inspector.
    let image = if ui.is_rect_visible(tile) {
        app.materials[index].texture.clone().and_then(|id| app.material_image(ui.ctx(), &id))
    } else {
        None
    };
    let material = &app.materials[index];
    let font_size = if width < 80.0 { 14.0 } else { 17.0 };
    let caption =
        ui.painter()
            .layout_no_wrap(material.name.clone(), FontId::proportional(font_size), chrome::colors(ui).ink);
    let painter = ui.painter();
    let [r, g, b, a] = material.color;
    if image.is_some() {
        super::materials::draw_texture_swatch(ui, tile, material.color, image.as_ref());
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
            Stroke::new(1.0_f32, chrome::colors(ui).muted),
        );
    } else {
        painter.rect_filled(tile, 0, Color32::from_rgb(r, g, b));
    }
    painter.rect_stroke(
        tile,
        0,
        Stroke::new(1.0_f32, chrome::colors(ui).muted),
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
        .galley(anchor - caption.size() / 2.0, caption, chrome::colors(ui).ink);
    response.clicked()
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
    chevron(ui.painter(), toggle.right_center() - Vec2::new(11., 0.), expanded);
    let heading = ui.painter().text(
        toggle.left_center(),
        Align2::LEFT_CENTER,
        title,
        chrome::medium(if compact { 18.0 } else { 20.0 }),
        chrome::colors(ui).ink,
    );
    if let Some(detail) = detail {
        let mut text = egui::text::LayoutJob::simple_singleline(
            detail.to_owned(),
            FontId::proportional(if compact { 14.0 } else { 15.0 }),
            chrome::colors(ui).muted,
        );
        text.wrap.max_width = (toggle.right() - heading.right() - 38.).max(1.);
        text.wrap.max_rows = 1;
        let galley = ui.painter().layout_job(text);
        if galley.elided {
            response.on_hover_text(detail);
        }
        let at = toggle.right_center() - Vec2::new(26. + galley.size().x, galley.size().y * 0.5);
        ui.painter().galley(at, galley, chrome::colors(ui).muted);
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
        Stroke::new(1.1_f32, chrome::context_colors(painter.ctx()).ink),
    ));
}
