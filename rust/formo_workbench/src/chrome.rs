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
pub(crate) const RAIL_INSET: i8 = 18;
pub(crate) const TOOL_TILE_SIDE: f32 = 96.0;
const TOOL_ICON_SIDE: f32 = 40.0;
pub(crate) const SIDEBAR_TAB_ICON: f32 = 22.0;
pub(crate) const SIDEBAR_TAB_LARGE_ICON: f32 = 26.0;
const MODEL_TAB_START_INSET: f32 = 6.0;
const MODEL_TAB_END_INSET: f32 = 3.0;
const SIDEBAR_TAB_LABEL_GAP: f32 = 8.0;
pub(crate) const COMPACT_WIDTH: f32 = 1450.0;
pub(crate) const WINDOW_BUTTON_SIZE: Vec2 = Vec2::new(41.0, 42.0);
pub(crate) const WINDOW_CONTROLS_SPACE: f32 = if cfg!(windows) {
    3.0 * WINDOW_BUTTON_SIZE.x + 13.0
} else {
    0.0
};

pub(crate) fn narrow_workspace(window_width: f32) -> bool {
    window_width < 820.0
}

pub(crate) fn sidebar_labels(window_width: f32, preferred: bool) -> bool {
    preferred && !narrow_workspace(window_width)
}

pub(crate) fn rail_width(_chinese: bool) -> f32 {
    TOOL_TILE_SIDE + 2.0 * f32::from(RAIL_INSET)
}

pub(crate) fn rail_margin(window_width: f32) -> egui::Margin {
    egui::Margin {
        left: RAIL_INSET,
        right: RAIL_INSET,
        top: if narrow_workspace(window_width) {
            9
        } else {
            24
        },
        bottom: 2,
    }
}

pub(crate) fn inspector_width(window_width: f32) -> f32 {
    if window_width < COMPACT_WIDTH {
        302.0
    } else {
        402.0
    }
}

pub(crate) fn inspector_labels(window_width: f32, preferred: bool) -> bool {
    preferred && window_width >= COMPACT_WIDTH
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SidebarTabCaption {
    Hidden,
    Beside(f32),
}

pub(crate) fn model_tabs(
    ui: &mut egui::Ui,
    labels: Option<[&str; 4]>,
) -> (egui::Rect, [egui::Rect; 4], egui::Rect, SidebarTabCaption) {
    let width = ui.available_width();
    let row = VIEW_STRIP_HEIGHT;
    let (_, strip) = ui.allocate_space(Vec2::new(width, row));
    let labels = labels.filter(|_| width >= 396.0);
    let options_width = if labels.is_some() { 30.0 } else { 32.0 };
    let options = egui::Rect::from_min_size(
        strip.right_top() - Vec2::X * options_width,
        Vec2::new(options_width, row),
    );
    let usable = strip.width() - options_width - 2.0;
    let (minimums, caption) = labels.map_or(([0.0; 4], SidebarTabCaption::Hidden), |labels| {
        // A change of active tab must not move the other hit targets.
        let text_widths = labels.map(|label| {
            [false, true]
                .map(|selected| {
                    ui.painter()
                        .layout_no_wrap(label.to_owned(), sidebar_tab_font(selected), INK)
                        .size()
                        .x
                })
                .into_iter()
                .fold(0.0, f32::max)
        });
        let beside = text_widths.map(|width| {
            MODEL_TAB_START_INSET
                + SIDEBAR_TAB_ICON
                + SIDEBAR_TAB_LABEL_GAP
                + width
                + MODEL_TAB_END_INSET
        });
        if beside.iter().sum::<f32>() <= usable {
            (beside, SidebarTabCaption::Beside(MODEL_TAB_START_INSET))
        } else {
            ([0.0; 4], SidebarTabCaption::Hidden)
        }
    });
    let extra = (usable - minimums.iter().sum::<f32>()) / 4.0;
    let mut left = strip.left() + 2.0;
    let tabs = std::array::from_fn(|index| {
        let tab_width = minimums[index] + extra;
        let tab =
            egui::Rect::from_min_size(egui::pos2(left, strip.top()), Vec2::new(tab_width, row));
        left += tab_width;
        tab
    });
    (strip, tabs, options, caption)
}

pub(crate) static INTER_MEDIUM: &[u8] = include_bytes!("../../../resources/fonts/Inter-Medium.ttf");
pub(crate) static HAN_REGULAR: &[u8] =
    include_bytes!("../../../resources/fonts/SourceHanSansCN-Regular.otf");
#[cfg(not(target_arch = "wasm32"))]
pub(crate) static HAN_MEDIUM: &[u8] = include_bytes!("../../../resources/fonts/SourceHanSansCN-Medium.otf");
#[cfg(target_arch = "wasm32")]
pub(crate) static HAN_MEDIUM: &[u8] = include_bytes!("../assets/ui-medium.otf");

// The installed Windows UI font covers scripts missing from the bundled
// families. Never package it or change the fonts used for model outlines.
#[cfg(windows)]
fn windows_ui_fallback() -> Option<Arc<FontData>> {
    use std::{io::Read, sync::OnceLock};
    static FONT: OnceLock<Option<Arc<FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
        ["segoeui.ttf", "arial.ttf"].into_iter().find_map(|file| {
            use ab_glyph::Font;
            let mut bytes = Vec::new();
            const MAX: u64 = 4 * 1024 * 1024;
            std::fs::File::open(dir.join(file))
                .ok()?
                .take(MAX + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() as u64 > MAX {
                return None;
            }
            let face = ab_glyph::FontRef::try_from_slice(&bytes).ok()?;
            if face.glyph_id('א').0 == 0 {
                return None;
            }
            Some(Arc::new(FontData::from_owned(bytes)))
        })
    })
    .clone()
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
        "Inter Medium".into(),
        Arc::new(FontData::from_static(INTER_MEDIUM)),
    );
    fonts.font_data.insert(
        "Inter Bold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../resources/fonts/Inter-Bold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Source Han Sans".into(),
        Arc::new(FontData::from_static(HAN_REGULAR)),
    );
    fonts.font_data.insert(
        "Source Han Sans Medium".into(),
        Arc::new(FontData::from_static(HAN_MEDIUM)),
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
        vec![
            "Inter Medium".into(),
            "Source Han Sans Medium".into(),
            #[cfg(target_arch = "wasm32")]
            "Source Han Sans".into(), // Readable even while a title's shard is in flight.
        ],
    );
    fonts.families.insert(
        document_bold_family(),
        vec!["Inter Bold".into(), "Source Han Sans".into()],
    );
    let proportional = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    proportional.insert(0, "Inter".into());
    proportional.push("Source Han Sans".into());
    #[cfg(windows)]
    if let Some(data) = windows_ui_fallback() {
        let key = "Windows UI fallback";
        fonts.font_data.insert(key.into(), data);
        for family in [
            FontFamily::Proportional,
            heading_family(),
            document_bold_family(),
        ] {
            fonts.families.entry(family).or_default().push(key.into());
        }
    }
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
    style.visuals.widgets.active.weak_bg_fill = LINE;
    style.visuals.widgets.active.bg_stroke = Stroke::NONE;
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.interact_size.y = 28.0;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, FontFamily::Proportional),
    );
    if let Some(heading) = style.text_styles.get_mut(&egui::TextStyle::Heading) {
        heading.family = heading_family();
    }
    ctx.set_style(style);
}

pub(crate) fn brand_family() -> FontFamily {
    FontFamily::Name("FORMO Wordmark".into())
}

pub(crate) fn heading_family() -> FontFamily {
    FontFamily::Name("FORMO Heading".into())
}

pub(crate) fn medium(size: f32) -> egui::FontId {
    egui::FontId::new(size, heading_family())
}

pub(crate) fn document_bold_family() -> FontFamily {
    FontFamily::Name("FORMO Document Bold".into())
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
            "section_box_cut",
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
            "flip",
            "outer_shell",
            "solid_union",
            "solid_subtract",
            "solid_trim",
            "solid_intersect",
            "solid_split",
            "offset",
            "tape",
            "guide_point",
            "orbit",
            "pan",
            #[cfg(not(target_arch = "wasm32"))]
            "position_camera",
            #[cfg(not(target_arch = "wasm32"))]
            "walk",
            #[cfg(not(target_arch = "wasm32"))]
            "look_around",
            #[cfg(not(target_arch = "wasm32"))]
            "first_person",
            "eraser",
            "paint",
            "model",
            "search",
            "panel_browser",
            "panel_bim",
            "panel_render",
            "north",
            "panel_options",
            "tree-document",
            "tree_cube",
            "chevron_left",
            "chevron_down",
            "plus",
            "layers_panel",
            "layer_active",
            "layer_inactive",
            "layers_order",
            "layers_to_active",
            "layers_rename",
            "scenes_list",
            "scenes_thumbs",
            "folder_add",
            "tree-folder",
            "styles",
            "section",
            "sheet_views",
            "sheet_layout",
            "sheet_items",
            "sheet_pages",
            "print_preview",
            "toolbox",
            "four_views",
            "terrain_grid",
            "photo_match",
            "dimension",
            "text",
            "zoom",
            "tree-eye",
            "tree-isolate",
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
            let ink = if key == "layer_active" { MARKER } else { INK };
            let ink = format!("#{:02x}{:02x}{:02x}", ink.r(), ink.g(), ink.b());
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g color="{ink}" stroke="#26231f" stroke-width="1.7" fill="none" stroke-linecap="round" stroke-linejoin="round">{paths}</g></svg>"##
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
const SELECTION_LABEL_INSET: f32 = 15.0;
const SIDEBAR_TAB_FONT_SIZE: f32 = 14.0;
const RAIL_ARROW_HEIGHT: f32 = 24.0;

fn sidebar_tab_font(selected: bool) -> egui::FontId {
    if selected {
        medium(SIDEBAR_TAB_FONT_SIZE)
    } else {
        egui::FontId::proportional(SIDEBAR_TAB_FONT_SIZE)
    }
}

fn tool_rail_viewport(available: f32, row: f32, gap: f32, count: usize) -> (f32, bool) {
    let pitch = row + gap;
    let content = count as f32 * pitch - gap;
    if content <= available {
        return (content, false);
    }
    let room = (available - RAIL_ARROW_HEIGHT - gap).max(0.0);
    let rows = ((room + gap) / pitch).floor();
    // A browser can be resized below a single tile plus its scroll controls.
    let viewport = if rows >= 1.0 {
        rows * pitch - gap
    } else {
        room
    };
    (viewport, true)
}

fn tool_rail_step(offset: f32, max_offset: f32, pitch: f32, down: bool) -> f32 {
    let next_row = if down {
        ((offset + 0.5) / pitch).floor() + 1.0
    } else {
        ((offset - 0.5) / pitch).ceil() - 1.0
    };
    (next_row * pitch).clamp(0.0, max_offset)
}

fn tool_rail_arrow(center: egui::Pos2, down: bool) -> [egui::Pos2; 3] {
    let dy = if down { 2.25 } else { -2.25 };
    [
        center + Vec2::new(-4.5, -dy),
        center + Vec2::new(0.0, dy),
        center + Vec2::new(4.5, -dy),
    ]
}

pub(crate) fn tool_rail(
    ui: &mut egui::Ui,
    id: &'static str,
    count: usize,
    chinese: bool,
    draw_rows: impl FnOnce(&mut egui::Ui),
) {
    let gap = ui.spacing().item_spacing.y;
    let (height, overflow) = tool_rail_viewport(ui.available_height(), TOOL_TILE_SIDE, gap, count);
    let previous_clip_margin = ui.visuals().clip_rect_margin;
    ui.visuals_mut().clip_rect_margin = 0.0;
    let output = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .animated(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| ui.vertical_centered(draw_rows));
    ui.visuals_mut().clip_rect_margin = previous_clip_margin;
    if !overflow {
        return;
    }
    let offset = output.state.offset.y;
    let max_offset = (output.content_size.y - output.inner_rect.height()).max(0.0);
    let label_up = if chinese {
        "向上滚动工具"
    } else {
        "Previous tools"
    };
    let label_down = if chinese {
        "向下滚动工具"
    } else {
        "More tools below"
    };
    ui.add_space((ui.available_height() - RAIL_ARROW_HEIGHT - gap).max(0.0));
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), RAIL_ARROW_HEIGHT),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let button_width = 36.0;
            let width = 2.0 * button_width + ui.spacing().item_spacing.x;
            ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
            ui.spacing_mut().interact_size.y = RAIL_ARROW_HEIGHT;
            for (label, down, enabled) in [
                (label_up, false, offset > 0.5),
                (label_down, true, offset < max_offset - 0.5),
            ] {
                let button = ui.add_enabled(
                    enabled,
                    egui::Button::new("")
                        .min_size(Vec2::new(button_width, RAIL_ARROW_HEIGHT))
                        .frame(false),
                );
                button.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
                });
                paint_control(ui, &button, button.rect, false);
                let ink = if button.enabled() {
                    INK
                } else {
                    INK.gamma_multiply(0.4)
                };
                ui.painter().add(egui::Shape::line(
                    tool_rail_arrow(button.rect.center(), down).to_vec(),
                    Stroke::new(1.5_f32, ink),
                ));
                if sidebar_hint(button, label, true).clicked() {
                    let mut state = egui::scroll_area::State::default();
                    state.offset.y = tool_rail_step(offset, max_offset, TOOL_TILE_SIDE + gap, down);
                    state.store(ui.ctx(), output.id);
                    ui.ctx().request_repaint();
                }
            }
        },
    );
}

pub(crate) fn dialog_width(ctx: &Context, max_content_width: f32) -> f32 {
    (ctx.content_rect().width() - 2.0 * f32::from(DIALOG_INSET) - 32.0)
        .clamp(1.0, max_content_width)
}

pub(crate) fn modal<T>(
    ctx: &Context,
    id: &'static str,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    modal_inset(ctx, id, DIALOG_INSET, contents)
}

// Keep the reviewed pick visible when there is room beside it. Anchor to
// the original shortcut position so the buttons stay put as the cursor moves.
pub(crate) fn action_modal<T>(
    ctx: &Context,
    origin: Option<egui::Pos2>,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    let Some(point) = origin else {
        return modal(ctx, "workbench action", contents);
    };
    let bounds = ctx.content_rect();
    let space = dialog_width(ctx, 416.) + 2. * f32::from(DIALOG_INSET) + 32.;
    let id = egui::Id::new("hover removal review");
    let area = egui::Modal::default_area(id);
    let area = if bounds.right() - point.x >= space && point.x <= bounds.center().x {
        area.anchor(egui::Align2::RIGHT_CENTER, Vec2::new(-16., 0.))
    } else if point.x - bounds.left() >= space {
        area.anchor(egui::Align2::LEFT_CENTER, Vec2::new(16., 0.))
    } else {
        area
    };
    let modal = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::from_black_alpha(24));
    show_modal(ctx, modal, DIALOG_INSET, contents)
}

pub(crate) fn modal_inset<T>(
    ctx: &Context,
    id: &'static str,
    inset: i8,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    let modal = egui::Modal::new(egui::Id::new(id))
        .backdrop_color(Color32::from_black_alpha(24));
    show_modal(ctx, modal, inset, contents)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn preview_bar<T>(
    ctx: &Context,
    id: &'static str,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    let id = egui::Id::new(id);
    let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, Vec2::new(0., 12.));
    let modal = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::TRANSPARENT);
    show_modal(ctx, modal, 10, contents)
}

fn show_modal<T>(
    ctx: &Context,
    modal: egui::Modal,
    inset: i8,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    let frame = egui::Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(7)
        .inner_margin(inset)
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(38),
        });
    modal.frame(frame).show(ctx, |ui| {
        let style = ui.style_mut();
        for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
            style
                .text_styles
                .insert(role, egui::FontId::proportional(16.0));
        }
        style
            .text_styles
            .insert(egui::TextStyle::Heading, medium(24.0));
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
    egui::Button::new(
        egui::RichText::new(label)
            .font(medium(16.0))
            .color(Color32::WHITE),
    )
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
    egui::Popup::menu(response).width(224.0).style(menu_style)
}

pub(crate) fn context_menu(response: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(response)
        .width(224.0)
        .style(menu_style)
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

#[path = "color_controls.rs"]
mod color_controls;
pub(crate) use color_controls::{
    color_edit, hex as color_hex, read_hex as parse_color_hex, state_button,
};

pub(crate) fn multiline_text(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(
        dialog_input(
            egui::TextEdit::multiline(text)
                .desired_rows(3)
                .hint_text(hint),
        )
        .desired_width(ui.available_width()),
    )
}

pub(crate) fn apply_multiline(ctx: &Context) -> bool {
    ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
}

pub(crate) fn menu_row(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let padding = ui.spacing().button_padding;
    ui.spacing_mut().button_padding.x = SELECTION_LABEL_INSET;
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(label)
            .shortcut_text(shortcut)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .truncate()
            .min_size(Vec2::new(ui.available_width(), MENU_ROW_HEIGHT)),
    );
    ui.spacing_mut().button_padding = padding;
    ui.painter().set(
        background,
        control_background(&response, response.rect, selected),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            response.enabled(),
            selected,
            label,
        )
    });
    response
}

pub(crate) fn control_background(
    response: &egui::Response,
    rect: egui::Rect,
    selected: bool,
) -> egui::Shape {
    marked_background(response, rect, selected, Vec2::new(3.0, rect.height()))
}

pub(crate) fn horizontal_control_background(
    response: &egui::Response,
    rect: egui::Rect,
    selected: bool,
) -> egui::Shape {
    marked_background(response, rect, selected, Vec2::new(rect.width(), 3.0))
}

fn marked_background(
    response: &egui::Response,
    rect: egui::Rect,
    selected: bool,
    marker_size: Vec2,
) -> egui::Shape {
    use egui::{Shape, StrokeKind};
    let pressed = response.is_pointer_button_down_on() && response.contains_pointer();
    let fill = if response.enabled() && pressed {
        LINE
    } else if selected {
        ACTIVE
    } else if response.enabled() && response.hovered() {
        Color32::from_rgb(236, 233, 228)
    } else {
        return if response.has_focus() {
            Shape::rect_stroke(
                rect.shrink(1.0),
                0,
                Stroke::new(1.0_f32, INK),
                StrokeKind::Inside,
            )
        } else {
            Shape::Noop
        };
    };
    let mut shapes = vec![Shape::rect_filled(rect, 0, fill)];
    if selected && !pressed {
        shapes.push(Shape::rect_filled(
            egui::Rect::from_min_size(rect.min, marker_size),
            0,
            MARKER,
        ));
    }
    if response.has_focus() {
        shapes.push(Shape::rect_stroke(
            rect.shrink(1.0),
            0,
            Stroke::new(1.0_f32, INK),
            StrokeKind::Inside,
        ));
    }
    Shape::Vec(shapes)
}

pub(crate) fn paint_control(
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
    selected: bool,
) {
    ui.painter()
        .add(control_background(response, rect, selected));
}

pub(crate) fn sidebar_hint(
    response: egui::Response,
    hint: impl Into<egui::WidgetText>,
    show_on_focus: bool,
) -> egui::Response {
    let hint = hint.into();
    if show_on_focus
        && response.has_focus()
        && response.interact_rect.is_positive()
        && !response.clicked()
        && !egui::Popup::is_any_open(&response.ctx)
    {
        egui::Tooltip::for_widget(&response).show(|ui| ui.label(hint));
        response
    } else if response.enabled() {
        response.on_hover_text(hint)
    } else {
        response.on_disabled_hover_text(hint)
    }
}

fn tool_caption(
    ui: &egui::Ui,
    label: &str,
    mut font: egui::FontId,
    color: Color32,
) -> Arc<egui::Galley> {
    let layout = |font| ui.painter().layout_no_wrap(label.to_owned(), font, color);
    let caption = layout(font.clone());
    let available = TOOL_TILE_SIDE - 2.0 * 8.0;
    if caption.size().x <= available {
        return caption;
    }
    // Keep a half-point allowance for the final pixel rounding at fractional scales.
    font.size = (font.size * (available - 0.5) / caption.size().x).min(16.25);
    layout(font)
}

pub(crate) fn paint_sidebar_tool(
    ui: &egui::Ui,
    response: &egui::Response,
    selected: bool,
    icons: &Icons,
    icon: &str,
    label: Option<(&str, egui::FontId)>,
) {
    paint_control(ui, response, response.rect, selected);
    if response.gained_focus() && !ui.clip_rect().contains_rect(response.rect) {
        response.scroll_to_me(None);
    }
    let center = response.rect.center();
    // Use the same icon baseline even when an individual caption needs a smaller size.
    let icon_center = if label.is_some() {
        center - Vec2::Y * 13.0
    } else {
        center
    };
    // The 24-unit SVG grid includes padding around its 20-unit artwork area.
    let texture_side = TOOL_ICON_SIDE * 24.0 / 20.0;
    if let Some(icon) = icons.image(icon, texture_side) {
        icon.paint_at(
            ui,
            egui::Rect::from_center_size(icon_center, Vec2::splat(texture_side)),
        );
    }
    if let Some((label, font)) = label {
        let color = if response.enabled() { INK } else { MUTED };
        let caption = tool_caption(ui, label, font, color);
        let anchor = center + Vec2::Y * ((texture_side + 6.0) / 2.0);
        ui.painter()
            .galley(anchor - caption.size() * 0.5, caption, color);
    }
}

pub(crate) fn sidebar_tab(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    icon: Option<egui::Image<'_>>,
    label: &str,
    selected: bool,
    label_inset: Option<f32>,
) -> egui::Response {
    let caption = label_inset.map_or(SidebarTabCaption::Hidden, SidebarTabCaption::Beside);
    sidebar_tab_with_caption(ui, rect, id, icon, label, selected, caption)
}

pub(crate) fn sidebar_tab_with_caption(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    icon: Option<egui::Image<'_>>,
    label: &str,
    selected: bool,
    caption: SidebarTabCaption,
) -> egui::Response {
    let response = ui.interact(rect, id, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    ui.painter()
        .add(horizontal_control_background(&response, rect, selected));
    let (icon_center, text) = match caption {
        SidebarTabCaption::Hidden => (rect.center(), None),
        SidebarTabCaption::Beside(inset) => {
            let start = rect.left_center() + Vec2::X * inset;
            (
                start + Vec2::X * SIDEBAR_TAB_ICON / 2.0,
                Some((
                    start + Vec2::X * (SIDEBAR_TAB_ICON + SIDEBAR_TAB_LABEL_GAP),
                    egui::Align2::LEFT_CENTER,
                )),
            )
        }
    };
    if let Some(icon) = icon {
        let size = icon.size().unwrap_or(Vec2::splat(SIDEBAR_TAB_ICON));
        icon.paint_at(ui, egui::Rect::from_center_size(icon_center, size));
    }
    if let Some((position, align)) = text {
        ui.painter()
            .text(position, align, label, sidebar_tab_font(selected), INK);
    }
    sidebar_hint(response, label, caption == SidebarTabCaption::Hidden)
}

pub(crate) fn accent(painter: &egui::Painter, area: egui::Rect) {
    painter.rect_filled(area, 0, ACTIVE);
    painter.rect_filled(
        egui::Rect::from_min_size(area.min, Vec2::new(3.0, area.height())),
        0,
        MARKER,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_headings_cover_both_languages_without_changing_body_or_document_weight() {
        let ctx = Context::default();
        setup(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let heading = medium(20.0);
            assert_eq!(
                ctx.style().text_styles[&egui::TextStyle::Body].family,
                FontFamily::Proportional
            );
            ctx.fonts_mut(|fonts| {
                assert!(fonts.has_glyphs(&heading, "View properties 视图属性"));
                let expected = vec!["Inter Medium", "Source Han Sans Medium"];
                #[cfg(windows)]
                let expected = if windows_ui_fallback().is_some() {
                    assert!(fonts.has_glyphs(&heading, "אב"));
                    assert!(fonts.has_glyphs(&egui::FontId::proportional(14.), "אב"));
                    let mut with_fallback = expected;
                    with_fallback.push("Windows UI fallback");
                    with_fallback
                } else {
                    expected
                };
                let families = &fonts.definitions().families;
                assert_eq!(families[&heading.family], expected);
                assert_eq!(families[&document_bold_family()][0], "Inter Bold");
            });
        });
    }

    #[test]
    fn tool_names_leave_eight_points_on_each_side_at_display_scales() {
        for scale in [1.0, 1.25] {
            let ctx = Context::default();
            setup(&ctx);
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for name in ["Rectangle", "Dimension", "Select", "插入视图"] {
                        let caption = tool_caption(ui, name, egui::FontId::proportional(18.0), INK);
                        assert_eq!(caption.text(), name);
                        assert_eq!(caption.rows.len(), 1);
                        assert!(
                            (TOOL_TILE_SIDE - caption.size().x) * 0.5 >= 8.0,
                            "{name} at {scale}"
                        );
                        let size = caption.job.sections[0].format.font_id.size;
                        if matches!(name, "Rectangle" | "Dimension") {
                            assert!((15.75..=16.25).contains(&size), "{name} at {scale}: {size}");
                        } else {
                            assert_eq!(size, 18.0);
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn short_tool_rails_fit_only_complete_tiles() {
        assert_eq!(
            tool_rail_viewport(418.0, TOOL_TILE_SIDE, 3.0, 8),
            (294.0, true)
        );
        assert_eq!(
            tool_rail_viewport(366.0, TOOL_TILE_SIDE, 7.0, 6),
            (302.0, true)
        );
        assert_eq!(
            tool_rail_viewport(792.0, TOOL_TILE_SIDE, 3.0, 8),
            (789.0, false)
        );

        let ctx = Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(560.0, 560.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::TopBottomPanel::top("test-rail-caption")
                .exact_height(62.0)
                .show(ctx, |_| {});
            egui::TopBottomPanel::bottom("test-rail-status")
                .exact_height(48.0)
                .show(ctx, |_| {});
            egui::SidePanel::left("test-rail")
                .exact_width(rail_width(false))
                .frame(strip().inner_margin(rail_margin(560.0)))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    tool_rail(ui, "test-tools", 8, false, |ui| {
                        let clip = ui.clip_rect();
                        assert_eq!(clip.height(), 393.0);
                        for index in 0..8 {
                            let row = ui
                                .add(
                                    egui::Button::new("")
                                        .frame(false)
                                        .min_size(Vec2::splat(TOOL_TILE_SIDE)),
                                )
                                .rect;
                            assert_eq!(row.size(), Vec2::splat(TOOL_TILE_SIDE));
                            assert_eq!(row.center().x, clip.center().x);
                            if index < 4 {
                                assert!(clip.contains_rect(row));
                            } else {
                                assert!(row.top() > clip.bottom());
                            }
                        }
                    });
                });
        });
        let arrows: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Path(path) if path.points.len() == 3 => Some(&path.points),
                _ => None,
            })
            .collect();
        assert_eq!(arrows.len(), 2);
        let center = egui::Rect::from_points(arrows[0]).center().y;
        for (up, down) in arrows[0].iter().zip(arrows[1]) {
            assert_eq!(up.y - center, center - down.y);
            assert_eq!(down.x - up.x, 44.0);
        }
    }

    #[test]
    fn tool_rail_arrows_snap_to_rows_after_wheel_scroll() {
        assert_eq!(tool_rail_step(0.0, 204.0, 68.0, true), 68.0);
        assert_eq!(tool_rail_step(68.0, 204.0, 68.0, false), 0.0);
        assert_eq!(tool_rail_step(91.0, 204.0, 68.0, false), 68.0);
        assert_eq!(tool_rail_step(91.0, 204.0, 68.0, true), 136.0);
        assert_eq!(tool_rail_step(202.0, 204.0, 68.0, true), 204.0);
    }

    #[test]
    fn narrow_workspace_temporarily_hides_sidebar_labels() {
        assert!(narrow_workspace(819.0));
        assert!(!sidebar_labels(819.0, true));
        assert!(!narrow_workspace(820.0));
        assert!(sidebar_labels(820.0, true));
        assert!(!sidebar_labels(1500.0, false));
    }

    #[test]
    fn both_workspaces_share_the_same_canvas_origin_and_full_rows() {
        for (width, height, rows, right) in [
            (1680.0, 960.0, 8, 402.0),
            (1080.0, 760.0, 6, 302.0),
            (760.0, 640.0, 5, 302.0),
        ] {
            assert_eq!(rail_width(true), 132.0);
            assert_eq!(rail_width(false), 132.0);
            assert_eq!(CAPTION_HEIGHT + COMMAND_HEIGHT + VIEW_STRIP_HEIGHT, 173.0);
            assert_eq!(inspector_width(width), right);
            assert_eq!(inspector_labels(width, true), right == 402.0);
            let margin = rail_margin(width);
            let available =
                height - CAPTION_HEIGHT - STATUS_HEIGHT - f32::from(margin.top + margin.bottom);
            let (visible, overflow) = tool_rail_viewport(available, TOOL_TILE_SIDE, 3.0, 8);
            assert_eq!(visible, rows as f32 * 99.0 - 3.0);
            assert_eq!(overflow, rows < 8);
        }
    }

    #[test]
    fn model_tabs_fit_every_label_in_one_row() {
        let ctx = Context::default();
        setup(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let english = ["Structure", "Layers", "Scenes", "Display"];
            let chinese = ["结构", "图层", "场景", "显示"];
            egui::CentralPanel::default().show(ctx, |ui| {
                for (width, labels, expected_caption) in [
                    (302.0, None, SidebarTabCaption::Hidden),
                    (302.0, Some(english), SidebarTabCaption::Hidden),
                    (360.0, Some(english), SidebarTabCaption::Hidden),
                    (
                        396.0,
                        Some(english),
                        SidebarTabCaption::Beside(MODEL_TAB_START_INSET),
                    ),
                    (302.0, Some(chinese), SidebarTabCaption::Hidden),
                    (
                        402.0,
                        Some(chinese),
                        SidebarTabCaption::Beside(MODEL_TAB_START_INSET),
                    ),
                ] {
                    ui.allocate_ui(Vec2::new(width, VIEW_STRIP_HEIGHT), |ui| {
                        ui.set_width(width);
                        let (strip, slots, options, caption) = model_tabs(ui, labels);
                        assert_eq!(strip.height(), VIEW_STRIP_HEIGHT);
                        assert_eq!(caption, expected_caption);
                        assert_eq!(options.top(), strip.top());
                        assert_eq!(options.right(), strip.right());
                        assert!((slots[3].right() - options.left()).abs() < 0.01);
                        for slot in slots {
                            assert_eq!(slot.top(), strip.top());
                            assert_eq!(slot.bottom(), strip.bottom());
                        }
                        let Some(labels) = labels else { return };
                        for (label, slot) in labels.into_iter().zip(slots) {
                            let width = [false, true]
                                .map(|selected| {
                                    ctx.fonts_mut(|fonts| {
                                        fonts
                                            .layout_no_wrap(
                                                label.to_owned(),
                                                sidebar_tab_font(selected),
                                                INK,
                                            )
                                            .size()
                                            .x
                                    })
                                })
                                .into_iter()
                                .fold(0.0, f32::max);
                            let minimum = match caption {
                                SidebarTabCaption::Beside(inset) => {
                                    inset
                                        + SIDEBAR_TAB_ICON
                                        + SIDEBAR_TAB_LABEL_GAP
                                        + width
                                        + MODEL_TAB_END_INSET
                                }
                                SidebarTabCaption::Hidden => SIDEBAR_TAB_LARGE_ICON,
                            };
                            assert!(
                                minimum <= slot.width() + 0.01,
                                "{label} does not fit {slot:?}"
                            );
                        }
                    });
                }
            });
        });
    }
}
