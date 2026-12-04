use std::{collections::HashMap, sync::Arc};

use eframe::egui::{self, Color32, Context, FontData, FontFamily, Stroke, TextureHandle, Vec2};

pub(crate) const PAPER: Color32 = Color32::from_rgb(245, 244, 242);
pub(crate) const PANEL: Color32 = Color32::from_rgb(246, 245, 242);
pub(crate) const CANVAS: Color32 = Color32::from_rgb(244, 244, 242);
pub(crate) const LINE: Color32 = Color32::from_rgb(222, 221, 216);
pub(crate) const INK: Color32 = Color32::from_rgb(38, 35, 31);
pub(crate) const MUTED: Color32 = Color32::from_rgb(100, 95, 88);
pub(crate) const ACTIVE: Color32 = Color32::from_rgb(252, 225, 207);
pub(crate) const MARKER: Color32 = Color32::from_rgb(183, 46, 7);

// FORMO's approved desktop homepage, in logical pixels. Horizontal resizing
// changes the canvas before it changes the contents of any control.
pub(crate) const CAPTION_HEIGHT: f32 = 62.0;
pub(crate) const COMMAND_HEIGHT: f32 = 64.0;
pub(crate) const VIEW_STRIP_HEIGHT: f32 = 47.0;
pub(crate) const STATUS_HEIGHT: f32 = 48.0;
pub(crate) const RAIL_INSET: i8 = 12;
pub(crate) const COMPACT_WIDTH: f32 = 1450.0;
pub(crate) const WINDOW_BUTTON_SIZE: Vec2 = Vec2::new(41.0, 42.0);
pub(crate) const WINDOW_CONTROLS_SPACE: f32 = if cfg!(windows) {
    3.0 * WINDOW_BUTTON_SIZE.x + 13.0
} else {
    0.0
};

pub(crate) fn rail_width(chinese: bool) -> f32 {
    if chinese { 131.0 } else { 139.0 }
}

pub(crate) fn inspector_width(window_width: f32) -> f32 {
    (window_width * 0.24).round().clamp(300.0, 400.0) + 2.0
}

pub(crate) fn setup(ctx: &Context) {
    ctx.set_theme(egui::Theme::Light);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../resources/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Inter Bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../resources/fonts/Inter-Bold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Source Han Sans".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../resources/fonts/SourceHanSansCN-Regular.otf"
        ))),
    );
    fonts.font_data.insert(
        "FORMO Wordmark".into(),
        Arc::new(FontData::from_static(include_bytes!("../assets/brand.otf"))),
    );
    fonts
        .families
        .insert(brand_family(), vec!["FORMO Wordmark".into()]);
    fonts.families.insert(
        heading_family(),
        vec!["Inter Bold".into(), "Source Han Sans".into()],
    );
    let proportional = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    proportional.insert(0, "Inter".into());
    proportional.push("Source Han Sans".into());
    ctx.set_fonts(fonts);
    let mut style = egui::Style::default();
    style.visuals = egui::Visuals::light();
    style.visuals.override_text_color = Some(INK);
    style.visuals.panel_fill = PAPER;
    style.visuals.window_fill = PAPER;
    style.visuals.extreme_bg_color = Color32::from_rgb(251, 250, 248);
    style.visuals.selection.bg_fill = ACTIVE;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, MARKER);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        widget.corner_radius = 2.into();
        widget.expansion = 0.0;
    }
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.interact_size.y = 28.0;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, FontFamily::Proportional),
    );
    ctx.set_style(style);
}

pub(crate) fn brand_family() -> FontFamily {
    FontFamily::Name("FORMO Wordmark".into())
}

pub(crate) fn heading_family() -> FontFamily {
    FontFamily::Name("FORMO Heading".into())
}

pub(crate) struct Icons(HashMap<String, TextureHandle>);

impl Icons {
    pub fn new(ctx: &Context) -> Self {
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../../../resources/icons/glyphs.json")).unwrap();
        let keys = [
            "foldline",
            "new_file",
            "open_folder",
            "save",
            "present",
            "share_model",
            "file_export",
            "undo",
            "redo",
            "zoom_extents",
            "zoom",
            "zoom_window",
            "select",
            "line",
            "rectangle",
            "circle",
            "polygon",
            "arc3",
            "pushpull",
            "move",
            "rotate",
            "scale",
            "offset",
            "tape",
            "guide_point",
            "orbit",
            "pan",
            "eraser",
            "paint",
            "model",
            "search",
            "panel_browser",
            "panel_options",
            "tree-document",
            "tree_cube",
            "chevron_left",
            "chevron_down",
            "plus",
            "layers_panel",
            "scenes_list",
            "styles",
            "section",
            "sheet_views",
            "sheet_layout",
            "terrain_grid",
            "photo_match",
            "dimension",
            "text",
            "zoom",
            "tree-eye",
            "tree-inherited_eye_off",
            "tree-lock",
            "tree-lock_open",
            "tree-scene",
            "refresh",
            #[cfg(windows)]
            "window_minimize",
            #[cfg(windows)]
            "window_maximize",
            #[cfg(windows)]
            "window_restore",
            "window_close",
        ];
        let mut icons = HashMap::new();
        for key in keys {
            let Some(parts) = catalog["glyphs"][key].as_array() else {
                continue;
            };
            let paths: String = parts.iter().filter_map(serde_json::Value::as_str).collect();
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g color="#26231f" stroke="#26231f" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round">{paths}</g></svg>"##
            );
            let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
            let mut pixels = resvg::tiny_skia::Pixmap::new(48, 48).unwrap();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(2.0, 2.0),
                &mut pixels.as_mut(),
            );
            let image = egui::ColorImage::from_rgba_premultiplied([48, 48], pixels.data());
            icons.insert(
                key.to_owned(),
                ctx.load_texture(key, image, egui::TextureOptions::LINEAR),
            );
        }
        Self(icons)
    }

    pub fn image(&self, key: &str, size: f32) -> Option<egui::Image<'static>> {
        self.0
            .get(key)
            .map(|icon| egui::Image::new((icon.id(), Vec2::splat(size))))
    }
}

pub(crate) fn strip() -> egui::Frame {
    egui::Frame::new().fill(PAPER)
}

const DIALOG_INSET: i8 = 24;
const DIALOG_BUTTON_HEIGHT: f32 = 40.0;
const MENU_ROW_HEIGHT: f32 = 36.0;
const MENU_ROW_GAP: f32 = 2.0;

pub(crate) fn dialog_width(ctx: &Context, max_content_width: f32) -> f32 {
    (ctx.content_rect().width() - 2.0 * f32::from(DIALOG_INSET) - 32.0)
        .clamp(1.0, max_content_width)
}

pub(crate) fn modal<T>(
    ctx: &Context,
    id: &'static str,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    let frame = egui::Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(7)
        .inner_margin(DIALOG_INSET)
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(38),
        });
    egui::Modal::new(egui::Id::new(id))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(24))
        .show(ctx, |ui| {
            let style = ui.style_mut();
            for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
                style
                    .text_styles
                    .insert(role, egui::FontId::proportional(16.0));
            }
            style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new(24.0, heading_family()),
            );
            style.spacing.item_spacing = Vec2::new(12.0, 9.0);
            style.spacing.interact_size.y = 34.0;
            style.spacing.button_padding = Vec2::new(10.0, 4.0);
            paper_controls(style);
            contents(ui)
        })
}

pub(crate) fn paper_controls(style: &mut egui::Style) {
    style.visuals.selection.stroke = Stroke::new(1.0_f32, INK);
    let field = &mut style.visuals.widgets.inactive;
    field.weak_bg_fill = style.visuals.extreme_bg_color;
    field.bg_fill = style.visuals.extreme_bg_color;
    field.bg_stroke = Stroke::new(1.0_f32, LINE);
}

pub(crate) fn dialog_title(ui: &mut egui::Ui, title: &str) {
    ui.heading(title);
    ui.add_space(11.0);
}

pub(crate) fn dialog_footer<T>(ui: &mut egui::Ui, actions: impl FnOnce(&mut egui::Ui) -> T) -> T {
    ui.add_space(6.0);
    ui.separator();
    dialog_actions(ui, actions)
}

pub(crate) fn dialog_actions<T>(ui: &mut egui::Ui, actions: impl FnOnce(&mut egui::Ui) -> T) -> T {
    ui.add_space(11.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), DIALOG_BUTTON_HEIGHT),
        egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
        actions,
    )
    .inner
}

pub(crate) fn dialog_primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).color(Color32::WHITE))
        .fill(INK)
        .min_size(Vec2::new(104.0, DIALOG_BUTTON_HEIGHT))
}

pub(crate) fn dialog_secondary(label: &str) -> egui::Button<'_> {
    egui::Button::new(label)
        .frame_when_inactive(false)
        .min_size(Vec2::new(76.0, DIALOG_BUTTON_HEIGHT))
}

pub(crate) fn dialog_input(input: egui::TextEdit<'_>) -> egui::TextEdit<'_> {
    input
        .margin(egui::Margin::symmetric(10, 7))
        .min_size(Vec2::new(0.0, 36.0))
        .desired_width(f32::INFINITY)
}

pub(crate) fn menu_style(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
        style
            .text_styles
            .insert(role, egui::FontId::proportional(16.0));
    }
    style.spacing.menu_margin = egui::Margin::same(9);
    style.spacing.interact_size.y = MENU_ROW_HEIGHT;
    style.spacing.item_spacing = Vec2::new(10.0, MENU_ROW_GAP);
    style.spacing.button_padding = Vec2::new(10.0, 3.0);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, INK);
    for widget in [
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.weak_bg_fill = LINE;
        widget.bg_fill = LINE;
    }
}

pub(crate) fn menu(response: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::menu(response).style(menu_style)
}

pub(crate) fn context_menu(response: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(response).style(menu_style)
}

pub(crate) fn combo_box(id: impl std::hash::Hash) -> egui::ComboBox {
    egui::ComboBox::from_id_salt(id)
        .height(menu_list_height(220.0))
        .popup_style(menu_style.into())
}

pub(crate) fn combo_option<T: PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    value: T,
    label: impl AsRef<str>,
) -> egui::Response {
    let selected = *current == value;
    let enabled = ui.is_enabled();
    let label = label.as_ref();
    let mut response = menu_row(ui, label, "", selected, enabled);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, label)
    });
    if response.clicked() && !selected {
        *current = value;
        response.mark_changed();
    }
    response
}

pub(crate) fn menu_list_height(max_height: f32) -> f32 {
    let pitch = MENU_ROW_HEIGHT + MENU_ROW_GAP;
    (max_height / pitch).floor().max(1.0) * pitch - MENU_ROW_GAP
}

pub(crate) fn color_edit(ui: &mut egui::Ui, rgb: &mut [u8; 3], label: &str) -> egui::Response {
    let mut color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let mut button = ui
        .add(
            egui::Button::new("")
                .fill(color)
                .stroke(Stroke::new(1.0_f32, LINE))
                .min_size(Vec2::new(42.0, 28.0)),
        )
        .on_hover_text(label);
    button.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    let changed = menu(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.spacing_mut().slider_width = 260.0;
            egui::color_picker::color_picker_color32(
                ui,
                &mut color,
                egui::color_picker::Alpha::Opaque,
            )
        })
        .is_some_and(|response| response.inner);
    if changed {
        *rgb = [color.r(), color.g(), color.b()];
        button.mark_changed();
    }
    button
}

pub(crate) fn menu_row(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(label)
            .shortcut_text(shortcut)
            .selected(selected)
            .corner_radius(0)
            .frame_when_inactive(selected)
            .min_size(Vec2::new(ui.available_width(), MENU_ROW_HEIGHT)),
    );
    if selected && enabled {
        let rect = response.rect;
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
            0,
            MARKER,
        );
    }
    response
}

pub(crate) fn accent(painter: &egui::Painter, area: egui::Rect) {
    painter.rect_filled(area, 0, ACTIVE);
    painter.rect_filled(
        egui::Rect::from_min_size(area.min, Vec2::new(3.0, area.height())),
        0,
        MARKER,
    );
}
