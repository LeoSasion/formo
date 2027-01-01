use std::{collections::HashMap, sync::Arc};

use eframe::egui::{self, Color32, Context, FontData, FontFamily, Stroke, TextureHandle, Vec2};

mod workspace;
pub(crate) use workspace::{InterfaceTheme, fit_workspace, layout_width};
mod palette;
mod tones;
mod controls;
pub(crate) use controls::{dialog_primary, section, text_tab};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use controls::section_at_height;
pub(crate) use tones::Accent;
pub(crate) use palette::{apply_appearance, colors, context_colors, modeling_accent, system_swatch};
use palette::palette;

pub(crate) const NEUTRAL_TEMPERATURE: u16 = 6000;
pub(crate) const TEMPERATURE_RANGE: std::ops::RangeInclusive<u16> = 3500..=8500;

pub(crate) const PAPER: Color32 = Color32::from_rgb(245, 244, 242);
pub(crate) const PANEL: Color32 = Color32::from_rgb(246, 245, 242);
pub(crate) const CANVAS: Color32 = Color32::from_rgb(244, 244, 242);
pub(crate) const DARK_CANVAS: Color32 = Color32::from_rgb(16, 18, 21);
pub(crate) const LINE: Color32 = Color32::from_rgb(222, 221, 216);
pub(crate) const INK: Color32 = Color32::from_rgb(38, 35, 31);
pub(crate) const MUTED: Color32 = Color32::from_rgb(100, 95, 88);
pub(crate) const ACTIVE: Color32 = Color32::from_rgb(252, 225, 207);
pub(crate) const MARKER: Color32 = Color32::from_rgb(183, 46, 7);

// Baseline points at 1680 × 960. The whole workbench shares one UI scale.
pub(crate) const CAPTION_HEIGHT: f32 = 62.0;
pub(crate) const COMMAND_HEIGHT: f32 = 64.0;
pub(crate) const VIEW_STRIP_HEIGHT: f32 = 47.0;
pub(crate) const STATUS_HEIGHT: f32 = 48.0;
const LABELED_TILE_SIDE: f32 = 96.0;
const ICON_TILE_SIDE: f32 = 80.0;
const TOOL_ICON_SIDE: f32 = 40.0;
// The 24-unit SVG grid includes padding around its 20-unit artwork area.
const TOOL_TEXTURE_SIDE: f32 = TOOL_ICON_SIDE * 24.0 / 20.0;
pub(crate) const SIDEBAR_TAB_ICON: f32 = 22.0;
pub(crate) const SIDEBAR_TAB_LARGE_ICON: f32 = 26.0;
const MODEL_TAB_PADDING: f32 = 9.0;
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

#[derive(Clone, Copy)]
pub(crate) struct RailLayout {
    pub labels: bool,
    pub tile: f32,
    pub margin: egui::Margin,
}

impl RailLayout {
    pub fn new(window_width: f32, preferred: bool) -> Self {
        let labels = sidebar_labels(window_width, preferred);
        let (tile, inset, top) = if labels {
            (LABELED_TILE_SIDE, 18, 24)
        } else {
            (ICON_TILE_SIDE, 14, 16)
        };
        Self {
            labels,
            tile,
            margin: egui::Margin {
                left: inset,
                right: inset,
                top: if narrow_workspace(window_width) {
                    9
                } else {
                    top
                },
                bottom: 2,
            },
        }
    }

    pub fn width(self) -> f32 {
        self.tile + f32::from(self.margin.left + self.margin.right)
    }

    fn row_gap(self, available: f32, count: usize) -> f32 {
        // In the taller layout the labeled rail fits all eight default tools.
        // Interpolate in half-points between the two reference window heights.
        let height = available + f32::from(self.margin.top + self.margin.bottom);
        let range = (720.0 / 0.875 - CAPTION_HEIGHT - STATUS_HEIGHT)
            ..=(1080.0 / 1.125 - CAPTION_HEIGHT - STATUS_HEIGHT);
        let spacing = if self.labels { 8.0..=4.5 } else { 6.0..=10.0 };
        let preferred = (egui::remap_clamp(height, range, spacing) * 2.0).round() * 0.5;

        // Extra whitespace must never push a complete row below the fold.
        let (original, _) = tool_rail_viewport(available, self.tile, 3.0, count);
        let (spaced, _) = tool_rail_viewport(available, self.tile, preferred, count);
        if spaced < original { 3.0 } else { preferred }
    }
}

pub(crate) fn inspector_width(window_width: f32) -> f32 {
    if window_width < COMPACT_WIDTH {
        302.0
    } else {
        // Keep the space to the left of the inspector at its launch width
        // while the labeled inspector can still give up some padding.
        const LAUNCH_REMAINDER: f32 = 1500.0 - 402.0;
        (window_width - LAUNCH_REMAINDER).round().clamp(366.0, 402.0)
    }
}

pub(crate) fn inspector_labels(window_width: f32, preferred: bool) -> bool {
    preferred && window_width >= COMPACT_WIDTH
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SidebarTabCaption {
    Hidden,
    Beside { inset: f32, gap: f32 },
}

pub(crate) fn model_tabs(
    ui: &mut egui::Ui,
    labels: Option<[&str; 4]>,
) -> (egui::Rect, [egui::Rect; 4], egui::Rect, SidebarTabCaption) {
    let width = ui.available_width();
    let row = VIEW_STRIP_HEIGHT;
    let (_, strip) = ui.allocate_space(Vec2::new(width, row));
    let available = strip.width() - 2.0;
    let mut options_width = 44.0;
    let mut minimums = [0.0; 4];
    let mut caption = SidebarTabCaption::Hidden;
    if let Some(labels) = labels.filter(|_| width >= 360.0) {
        // A change of active tab must not move the other hit targets.
        let contents = labels.map(|label| {
            [false, true]
                .map(|selected| {
                    ui.painter()
                        .layout_no_wrap(label.to_owned(), sidebar_tab_font(selected), INK)
                        .size()
                        .x
                })
                .into_iter()
                .fold(0.0, f32::max)
                + SIDEBAR_TAB_ICON
        });
        // Share the remaining space between the menu and all four tabs.
        // Shrink the menu before tightening the icon-to-label gap.
        let spare = available - contents.iter().sum::<f32>();
        let padding = MODEL_TAB_PADDING + SIDEBAR_TAB_LABEL_GAP;
        let menu = (spare - 4.0 * padding).clamp(32.0, options_width);
        let per_tab = (spare - menu) / 4.0;
        if per_tab >= 6.0 {
            // Center each icon and its label as a pair. Reserve the larger
            // of the two font widths so selecting a tab never shifts its icon.
            let gap = (per_tab * 0.45).min(SIDEBAR_TAB_LABEL_GAP);
            let inset = (per_tab - gap) * 0.5;
            minimums = contents;
            options_width = menu;
            caption = SidebarTabCaption::Beside { inset, gap };
        }
    }
    let options = egui::Rect::from_min_size(
        strip.right_top() - Vec2::X * options_width,
        Vec2::new(options_width, row),
    );
    let extra = (available - options_width - minimums.iter().sum::<f32>()) / 4.0;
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
    ctx.set_style_of(egui::Theme::Light, workbench_style(egui::Visuals::light(), palette(false)));
    ctx.set_style_of(egui::Theme::Dark, workbench_style(egui::Visuals::dark(), palette(true)));
}

fn workbench_style(visuals: egui::Visuals, colors: &palette::Palette) -> egui::Style {
    let mut style = egui::Style { visuals, ..Default::default() };
    style.visuals.override_text_color = Some(colors.ink);
    style.visuals.panel_fill = colors.paper;
    style.visuals.window_fill = colors.paper;
    style.visuals.extreme_bg_color = colors.field;
    style.visuals.selection.bg_fill = colors.active;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, colors.marker);
    controls::apply_visuals(&mut style.visuals, colors);
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.interact_size.y = 28.0;
    // Make overflow discoverable before the pointer enters a menu or panel.
    // Floating handles do not change the column widths as rows appear.
    style.spacing.scroll.dormant_handle_opacity = 0.35;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, FontFamily::Proportional),
    );
    if let Some(heading) = style.text_styles.get_mut(&egui::TextStyle::Heading) {
        heading.family = heading_family();
    }
    style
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

pub(crate) struct Icons {
    textures: HashMap<String, TextureHandle>,
    rail: HashMap<&'static str, (String, TextureHandle)>,
    rail_pixels: u32,
    ink: Color32,
    marker: Color32,
}

fn rail_pixels(ctx: &Context) -> u32 {
    (TOOL_TEXTURE_SIDE * ctx.pixels_per_point())
        .round()
        .clamp(1.0, 512.0) as u32
}

fn rail_stroke(key: &str, pixels: u32) -> f32 {
    if key == "select" {
        return 1.7;
    }
    // Keep thin details legible at small sizes without thickening larger icons.
    egui::remap_clamp(pixels as f32, 42.0..=54.0, 1.55..=1.45)
}

fn icon_mask(paths: &str, side: u32, stroke: f32) -> egui::ColorImage {
    // White alpha masks take their tint at paint time, including during theme previews.
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><g color="#ffffff" stroke="currentColor" stroke-width="{stroke}" fill="none" stroke-linecap="round" stroke-linejoin="round">{paths}</g></svg>"##
    );
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).unwrap();
    let mut pixels = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
    let scale = side as f32 / 24.0;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    egui::ColorImage::from_rgba_premultiplied([side as usize; 2], pixels.data())
}

impl Icons {
    pub(crate) fn sync_theme(&mut self, ctx: &Context) {
        let colors = context_colors(ctx);
        self.ink = colors.ink;
        self.marker = colors.marker;
        let side = rail_pixels(ctx);
        if self.rail_pixels != side {
            self.rail_pixels = side;
            for (key, (paths, texture)) in &mut self.rail {
                let image = icon_mask(paths, side, rail_stroke(key, side));
                texture.set(image, egui::TextureOptions::LINEAR);
            }
        }
    }

    pub fn new(ctx: &Context) -> Self {
        let colors = context_colors(ctx);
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
            "freehand",
            "rectangle",
            "rotated_rect",
            "circle",
            "polygon",
            "arc3",
            "arc",
            "center_arc",
            "pie",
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
            "fillet",
            "tape",
            "protractor",
            "axes",
            "guide_point",
            "guide_circle",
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
            "chevron_up",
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
        let mut rail = HashMap::new();
        let side = rail_pixels(ctx);
        for key in keys {
            let Some(parts) = catalog["glyphs"][key].as_array() else {
                continue;
            };
            let paths: String = parts.iter().filter_map(serde_json::Value::as_str).collect();
            let image = icon_mask(&paths, 48, 1.7);
            icons.insert(
                key.to_owned(),
                ctx.load_texture(key, image, egui::TextureOptions::LINEAR),
            );
            if matches!(
                key,
                "select" | "line" | "rectangle" | "pushpull" | "move" | "rotate" | "tape" | "orbit"
            ) {
                let image = icon_mask(&paths, side, rail_stroke(key, side));
                let texture =
                    ctx.load_texture(format!("rail-{key}"), image, egui::TextureOptions::LINEAR);
                rail.insert(key, (paths, texture));
            }
        }
        Self {
            textures: icons,
            rail,
            rail_pixels: side,
            ink: colors.ink,
            marker: colors.marker,
        }
    }

    pub(crate) fn rail_image(&self, key: &str) -> Option<egui::Image<'static>> {
        let Some((_, texture)) = self.rail.get(key) else {
            return self.image(key, TOOL_TEXTURE_SIDE);
        };
        Some(egui::Image::new((texture.id(), Vec2::splat(TOOL_TEXTURE_SIDE))).tint(self.ink))
    }

    pub fn image(&self, key: &str, size: f32) -> Option<egui::Image<'static>> {
        let tint = if key == "layer_active" { self.marker } else { self.ink };
        self.textures
            .get(key)
            .map(|icon| egui::Image::new((icon.id(), Vec2::splat(size))).tint(tint))
    }
}

pub(crate) fn strip(ctx: &Context) -> egui::Frame {
    egui::Frame::new().fill(context_colors(ctx).paper)
}

const DIALOG_BUTTON_HEIGHT: f32 = 40.0;
pub(crate) const MENU_ROW_HEIGHT: f32 = 38.0;
const MENU_ROW_GAP: f32 = 4.0;
pub(crate) const SELECTION_LABEL_INSET: f32 = 16.0;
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
    rail: RailLayout,
    draw_rows: impl FnOnce(&mut egui::Ui),
) {
    let gap = rail.row_gap(ui.available_height(), count);
    ui.spacing_mut().item_spacing.y = gap;
    let pitch = rail.tile + gap;
    let (height, overflow) = tool_rail_viewport(ui.available_height(), rail.tile, gap, count);
    // Keep the first tool across label changes and clamp before drawing a taller viewport.
    // Accumulate smooth wheel/drag input in rows but only display complete rows.
    let row_id = ui.make_persistent_id((id, "first-row"));
    let max_offset = (count as f32 * pitch - gap - height).max(0.0);
    let row = ui
        .data(|data| data.get_temp::<f32>(row_id).unwrap_or_default())
        .min(max_offset / pitch);
    let offset = if height >= rail.tile {
        row.round() * pitch
    } else {
        row * pitch
    };
    let line = ui.ctx().options(|o| o.input_options.line_scroll_speed);
    let parent_clip = ui.clip_rect();
    let output = egui::ScrollArea::vertical()
        .id_salt(id)
        .vertical_scroll_offset(offset)
        .wheel_scroll_multiplier(Vec2::splat(pitch / line.max(1.0)))
        .max_height(height)
        .min_scrolled_height(0.0)
        .auto_shrink([false, false])
        .animated(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            // ScrollArea snaps its content to physical pixels. Match that origin
            // for both painting and hit testing at fractional UI scales.
            let top = ui.max_rect().top() + offset;
            let mut clip = parent_clip;
            clip.min.y = clip.min.y.max(top);
            clip.max.y = clip.max.y.min(top + height);
            ui.set_clip_rect(clip);
            ui.vertical_centered(draw_rows)
        });
    let delta = output.state.offset.y - offset;
    let next_row = (row + delta / pitch).clamp(0.0, max_offset / pitch);
    ui.data_mut(|data| data.insert_temp(row_id, next_row));
    if !overflow {
        return;
    }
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
                    colors(ui).ink
                } else {
                    colors(ui).ink.gamma_multiply(0.4)
                };
                ui.painter().add(egui::Shape::line(
                    tool_rail_arrow(button.rect.center(), down).to_vec(),
                    Stroke::new(1.5_f32, ink),
                ));
                if sidebar_hint(button, label, true).clicked() {
                    let target = tool_rail_step(offset, max_offset, pitch, down);
                    ui.data_mut(|data| data.insert_temp(row_id, target / pitch));
                    egui::scroll_area::State::default().store(ui.ctx(), output.id);
                    ui.ctx().request_repaint();
                }
            }
        },
    );
}

fn dialog_inset(ctx: &Context) -> i8 {
    let bounds = ctx.content_rect();
    if bounds.height() < 760. || bounds.width() < 840. { 24 } else { 30 }
}

pub(crate) fn dialog_width(ctx: &Context, max_content_width: f32) -> f32 {
    (ctx.content_rect().width() - 2.0 * f32::from(dialog_inset(ctx)) - 32.0)
        .clamp(1.0, max_content_width)
}

// Reserve the title, footer and window clearance before sizing a scrolling body.
pub(crate) fn dialog_body_height(ctx: &Context) -> f32 {
    (ctx.content_rect().height() - 2. * f32::from(dialog_inset(ctx)) - 156.).max(120.)
}

pub(crate) fn modal<T>(
    ctx: &Context,
    id: &'static str,
    contents: impl FnOnce(&mut egui::Ui) -> T,
) -> egui::containers::modal::ModalResponse<T> {
    modal_inset(ctx, id, dialog_inset(ctx), contents)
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
    let inset = dialog_inset(ctx);
    let space = dialog_width(ctx, 416.) + 2. * f32::from(inset) + 32.;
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
    show_modal(ctx, modal, inset, contents)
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
    let colors = context_colors(ctx);
    let frame = egui::Frame::new()
        .fill(colors.paper)
        .stroke(Stroke::new(1.0_f32, colors.line))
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
        style.spacing.item_spacing = Vec2::new(12.0, 10.0);
        style.spacing.interact_size.y = 36.0;
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        paper_controls(style);
        contents(ui)
    })
}

pub(crate) fn paper_controls(style: &mut egui::Style) {
    let border = style.visuals.widgets.noninteractive.bg_stroke;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, style.visuals.text_color());
    let field = &mut style.visuals.widgets.inactive;
    field.weak_bg_fill = style.visuals.extreme_bg_color;
    field.bg_fill = style.visuals.extreme_bg_color;
    field.bg_stroke = border;
}

pub(crate) fn dialog_title(ui: &mut egui::Ui, title: &str) {
    ui.heading(title);
    ui.add_space(14.0);
}

pub(crate) fn dialog_footer<T>(ui: &mut egui::Ui, actions: impl FnOnce(&mut egui::Ui) -> T) -> T {
    ui.add_space(11.0);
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
    style.spacing.menu_margin = egui::Margin::same(12);
    style.spacing.interact_size.y = MENU_ROW_HEIGHT;
    style.spacing.item_spacing = Vec2::new(10.0, MENU_ROW_GAP);
    style.spacing.button_padding = Vec2::new(SELECTION_LABEL_INSET, 4.0);
    let line = style.visuals.widgets.noninteractive.bg_stroke.color;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, style.visuals.text_color());
    for widget in [
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
        &mut style.visuals.widgets.open,
    ] {
        widget.weak_bg_fill = line;
        widget.bg_fill = line;
    }
}

pub(crate) fn menu(response: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::menu(response).width(232.0).style(menu_style)
}

pub(crate) fn context_menu(response: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(response)
        .width(232.0)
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

/// Section labels and the commands below share the same left edge.
pub(crate) fn menu_heading(ui: &mut egui::Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.add_space(SELECTION_LABEL_INSET);
        ui.label(egui::RichText::new(label).font(medium(16.)).color(colors(ui).muted));
    });
    ui.add_space(4.);
}

pub(crate) fn menu_list_height(max_height: f32) -> f32 {
    let pitch = MENU_ROW_HEIGHT + MENU_ROW_GAP;
    menu_rows_height(((max_height + MENU_ROW_GAP) / pitch).floor().max(1.) as usize)
}

pub(crate) fn menu_rows_height(count: usize) -> f32 {
    MENU_ROW_HEIGHT * count as f32 + MENU_ROW_GAP * count.saturating_sub(1) as f32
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
    let gap = ui.spacing().icon_spacing;
    ui.spacing_mut().button_padding.x = SELECTION_LABEL_INSET;
    let mut binding = shortcut;
    if !shortcut.is_empty() {
        ui.spacing_mut().icon_spacing = gap.max(8.0);
        // egui truncates only the first text, leaving the right column unconstrained.
        let room = ui.available_width() - 2. * (SELECTION_LABEL_INSET + ui.spacing().icon_spacing);
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |text: &str| {
            ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x
        };
        let mut space = room - width(shortcut);
        if let Some((primary, _)) = shortcut.split_once(" / ")
            && width(label) > space
        {
            binding = primary;
            space = room - width(primary);
        }
        // Avoid measuring ordinary commands again. Reserve enough text for
        // the start of a long command before displaying an unusually wide chord.
        if space < 64. && width(label) > space {
            binding = "";
        }
    }
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(label)
            .shortcut_text(binding)
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .truncate()
            .min_size(Vec2::new(ui.available_width(), MENU_ROW_HEIGHT)),
    );
    ui.spacing_mut().button_padding = padding;
    ui.spacing_mut().icon_spacing = gap;
    ui.painter().set(
        background,
        list_row_background(&response, selected),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            response.enabled(),
            selected,
            label,
        )
    });
    if binding != shortcut || (!shortcut.is_empty()
        && response.intrinsic_size.is_some_and(|size| size.x > response.rect.width() + 0.5))
    {
        let hint = format!("{label}\n{shortcut}");
        return if response.enabled() {
            response.on_hover_text(hint)
        } else {
            response.on_disabled_hover_text(hint)
        };
    }
    response
}

/// Keep list selections legible without repeating the large toolbar accent.
pub(crate) fn list_row_background(response: &egui::Response, selected: bool) -> egui::Shape {
    let rect = response.rect;
    let idle = control_background(response, rect, false);
    if !selected {
        return idle;
    }
    let c = context_colors(&response.ctx);
    let mark = egui::Rect::from_center_size(
        rect.left_center() + Vec2::X,
        Vec2::new(2., (rect.height() - 14.).max(2.)),
    );
    egui::Shape::Vec(vec![
        egui::Shape::rect_filled(rect, 2, c.paper.lerp_to_gamma(c.active, 0.42)),
        idle,
        egui::Shape::rect_filled(mark, 0, c.marker),
    ])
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
    let colors = context_colors(&response.ctx);
    let pressed = response.is_pointer_button_down_on() && response.contains_pointer();
    let fill = if selected && response.enabled() && pressed {
        colors.active.lerp_to_gamma(colors.ink, 0.10)
    } else if response.enabled() && pressed {
        colors.line
    } else if selected {
        colors.active
    } else if response.enabled() && response.hovered() {
        colors.hover
    } else {
        return if response.has_focus() {
            Shape::rect_stroke(
                rect.shrink(1.0),
                0,
                Stroke::new(1.0_f32, colors.marker),
                StrokeKind::Inside,
            )
        } else {
            Shape::Noop
        };
    };
    let mut shapes = vec![Shape::rect_filled(rect, 0, fill)];
    if selected {
        shapes.push(Shape::rect_filled(
            egui::Rect::from_min_size(rect.min, marker_size),
            0,
            colors.marker,
        ));
    }
    if response.has_focus() {
        shapes.push(Shape::rect_stroke(
            rect.shrink(1.0),
            0,
            Stroke::new(1.0_f32, colors.marker),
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
    let available = LABELED_TILE_SIDE - 2.0 * 8.0;
    if caption.size().x <= available {
        return caption;
    }
    // Keep a half-point allowance for the final pixel rounding at fractional scales.
    font.size = (font.size * (available - 0.5) / caption.size().x).min(16.25);
    if font.size < 14. && label.contains(' ') {
        // Long custom tools can use two lines below the original icon.
        font.size = 14.;
        let mut job = egui::text::LayoutJob::simple(label.to_owned(), font, color, available);
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 2;
        return ui.painter().layout_job(job);
    }
    layout(font)
}

pub(crate) fn reveal_on_focus(ui: &egui::Ui, response: &egui::Response) {
    if response.gained_focus() {
        // The clip extends past the visible list to allow for strokes.
        let target = response.rect.expand(ui.visuals().clip_rect_margin);
        if !ui.clip_rect().contains_rect(target) {
            ui.scroll_to_rect(target, None);
        }
    }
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
    reveal_on_focus(ui, response);
    let center = response.rect.center();
    // Use the same icon baseline even when an individual caption needs a smaller size.
    let icon_center = if label.is_some() {
        center - Vec2::Y * 13.0
    } else {
        center
    };
    if let Some(icon) = icons.rail_image(icon) {
        // add_enabled only dims the button itself. Its artwork is painted here.
        let icon = if ui.is_enabled() && !response.enabled() {
            icon.tint(ui.visuals().disable(icons.ink))
        } else {
            icon
        };
        icon.paint_at(
            ui,
            egui::Rect::from_center_size(icon_center, Vec2::splat(TOOL_TEXTURE_SIDE)),
        );
    }
    if let Some((label, font)) = label {
        let color = if response.enabled() { colors(ui).ink } else { colors(ui).muted };
        let caption = tool_caption(ui, label, font, color);
        let anchor = center + Vec2::Y * ((TOOL_TEXTURE_SIDE + 6.0) / 2.0);
        ui.painter()
            .galley(anchor - caption.rect.center().to_vec2(), caption, color);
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
    let caption = label_inset.map_or(SidebarTabCaption::Hidden, |inset| {
        SidebarTabCaption::Beside { inset, gap: SIDEBAR_TAB_LABEL_GAP }
    });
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
        SidebarTabCaption::Beside { inset, gap } => {
            let start = rect.left_center() + Vec2::X * inset;
            (
                start + Vec2::X * SIDEBAR_TAB_ICON / 2.0,
                Some((
                    start + Vec2::X * (SIDEBAR_TAB_ICON + gap),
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
            .text(position, align, label, sidebar_tab_font(selected), colors(ui).ink);
    }
    sidebar_hint(response, label, caption == SidebarTabCaption::Hidden)
}

pub(crate) fn accent(painter: &egui::Painter, area: egui::Rect) {
    let colors = context_colors(painter.ctx());
    painter.rect_filled(area, 0, colors.active);
    painter.rect_filled(
        egui::Rect::from_min_size(area.min, Vec2::new(3.0, area.height())),
        0,
        colors.marker,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_rail_icons_match_other_disabled_controls_with_or_without_labels() {
        let ctx = Context::default();
        let icons = Icons::new(&ctx);
        let line = icons.rail["line"].1.id();
        for labels in [true, false] {
            let frame = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for enabled in [true, false] {
                        let r = ui.add_enabled(
                            enabled,
                            egui::Button::new("").min_size(Vec2::splat(108.)),
                        );
                        let label = labels.then(|| ("Line", egui::FontId::proportional(16.)));
                        paint_sidebar_tool(ui, &r, false, &icons, "line", label);
                    }
                });
            });
            let tints: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(rect) if s.shape.texture_id() == line => Some(rect.fill),
                    _ => None,
                })
                .collect();
            assert_eq!(tints, [icons.ink, ctx.style().visuals.disable(icons.ink)]);
        }
    }

    #[test]
    fn tool_rail_masks_follow_physical_pixels_without_resizing_shared_icons() {
        let ctx = Context::default();
        let mut icons = Icons::new(&ctx);
        let line = icons.rail["line"].1.id();
        assert_eq!(icons.rail.len(), 8);
        assert_ne!(line, icons.textures["line"].id());
        assert!(!icons.rail.contains_key("zoom"));
        for (scale, side, stroke) in [(0.875, 42, 1.55), (1.0, 48, 1.5), (1.125, 54, 1.45)] {
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(egui::RawInput::default(), |ctx| icons.sync_theme(ctx));
            assert_eq!(icons.rail_pixels, side);
            assert_eq!(rail_stroke("line", side), stroke);
            assert_eq!(rail_stroke("select", side), 1.7);
            for (key, (_, texture)) in &icons.rail {
                assert_eq!(texture.size(), [side as usize; 2]);
                assert_eq!(icons.textures[*key].size(), [48; 2]);
            }
            let next = ctx.run(egui::RawInput::default(), |ctx| icons.sync_theme(ctx));
            assert_eq!(icons.rail["line"].1.id(), line);
            assert!(!next.textures_delta.set.iter().any(|(id, _)| *id == line));
        }
    }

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
    fn custom_tool_names_fit_at_readable_size_without_moving_the_icon() {
        let ctx = Context::default();
        setup(&ctx);
        for scale in [0.875, 1.0, 1.125] {
            ctx.set_pixels_per_point(scale);
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for name in [
                        "Rotated Rectangle",
                        "Change Axes",
                        "Bevel & Fillet",
                        "调整绘图轴",
                    ] {
                        let caption = tool_caption(ui, name, egui::FontId::proportional(18.0), INK);
                        let size = caption.job.sections[0].format.font_id.size;
                        assert!(size >= 14.0 && !caption.elided, "{name}: {size}");
                        assert!(
                            caption.size().x <= 80. && caption.size().y <= 38.,
                            "{name}: {:?}",
                            caption.size()
                        );
                    }
                });
            });
        }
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
                            (LABELED_TILE_SIDE - caption.size().x) * 0.5 >= 8.0,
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
            tool_rail_viewport(418.0, LABELED_TILE_SIDE, 3.0, 8),
            (294.0, true)
        );
        assert_eq!(
            tool_rail_viewport(366.0, LABELED_TILE_SIDE, 7.0, 6),
            (302.0, true)
        );
        assert_eq!(
            tool_rail_viewport(792.0, LABELED_TILE_SIDE, 3.0, 8),
            (789.0, false)
        );
        assert_eq!(
            tool_rail_viewport(418.0, ICON_TILE_SIDE, 3.0, 8),
            (329.0, true)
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
            let rail = RailLayout::new(560.0, true);
            egui::SidePanel::left("test-rail")
                .exact_width(rail.width())
                .frame(strip(ctx).inner_margin(rail.margin))
                .show(ctx, |ui| {
                    tool_rail(ui, "test-tools", 8, false, rail, |ui| {
                        let clip = ui.clip_rect();
                        assert_eq!(clip.height(), 412.0);
                        for index in 0..8 {
                            let row = ui
                                .add(
                                    egui::Button::new("")
                                        .frame(false)
                                        .min_size(Vec2::splat(rail.tile)),
                                )
                                .rect;
                            assert_eq!(row.size(), Vec2::splat(80.0));
                            assert_eq!(row.center().x, clip.center().x);
                            if index < 5 {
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
    fn tool_rail_keeps_whole_hit_targets_when_labels_change_after_scrolling() {
        for scale in [0.875, 1.0, 1.125] {
            check_rail_scroll(scale);
        }
    }

    fn check_rail_scroll(scale: f32) {
        let ctx = Context::default();
        let frame = |labels, lines: f32| {
            let rail = RailLayout::new(900.0, labels);
            let mut visible = Vec::new();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(900.0, 480.0),
                )),
                events: vec![egui::Event::PointerMoved(egui::pos2(54.0, 120.0))],
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                visible.clear();
                let line = ctx.options(|o| o.input_options.line_scroll_speed);
                ctx.input_mut(|input| input.smooth_scroll_delta.y = -lines * line);
                egui::SidePanel::left("scroll-test")
                    .exact_width(rail.width())
                    .resizable(false)
                    .frame(strip(ctx).inner_margin(rail.margin))
                    .show(ctx, |ui| {
                        tool_rail(ui, "tools", 8, false, rail, |ui| {
                            for index in 0..8 {
                                let response = ui.add(
                                    egui::Button::new("")
                                        .frame(false)
                                        .min_size(Vec2::splat(rail.tile)),
                                );
                                if response.interact_rect.is_positive() {
                                    visible.push(index);
                                    assert_eq!(response.interact_rect, response.rect);
                                    assert_eq!(response.rect.size(), Vec2::splat(rail.tile));
                                    let egui::Shape::Vec(shapes) =
                                        control_background(&response, response.rect, true)
                                    else {
                                        panic!("missing selected tool background");
                                    };
                                    assert_eq!(shapes[0].visual_bounding_rect(), response.rect);
                                }
                            }
                        });
                    });
            });
            visible
        };
        assert_eq!(frame(true, 0.0), [0, 1, 2, 3]);
        frame(true, 1.25);
        assert_eq!(frame(true, 0.0), [1, 2, 3, 4]);
        assert_eq!(frame(false, 0.0), [1, 2, 3, 4, 5]);
        frame(false, 1.0);
        assert_eq!(frame(true, 0.0), [2, 3, 4, 5]);
        frame(true, 3.0);
        assert_eq!(frame(true, 0.0), [4, 5, 6, 7]);
        assert_eq!(frame(false, 0.0), [3, 4, 5, 6, 7]);
    }

    #[test]
    fn narrow_workspace_temporarily_hides_sidebar_labels() {
        assert!(narrow_workspace(819.0));
        assert!(!RailLayout::new(819.0, true).labels);
        assert!(!narrow_workspace(820.0));
        assert!(RailLayout::new(820.0, true).labels);
        assert!(!RailLayout::new(1500.0, false).labels);
    }

    #[test]
    fn both_workspaces_share_the_same_canvas_origin_and_full_rows() {
        for (width, height, preferred, tile, inset, top, rows, right) in [
            (1680.0, 960.0, true, 96.0, 18, 24, 8, 402.0),
            (1680.0, 960.0, false, 80.0, 14, 16, 8, 402.0),
            (1080.0, 760.0, true, 96.0, 18, 24, 6, 302.0),
            (1080.0, 760.0, false, 80.0, 14, 16, 7, 302.0),
            (760.0, 640.0, true, 80.0, 14, 9, 5, 302.0),
        ] {
            let rail = RailLayout::new(width, preferred);
            assert_eq!(rail.tile, tile);
            assert_eq!(rail.width(), if rail.labels { 132.0 } else { 108.0 });
            assert_eq!(CAPTION_HEIGHT + COMMAND_HEIGHT + VIEW_STRIP_HEIGHT, 173.0);
            assert_eq!(inspector_width(width), right);
            assert_eq!(inspector_labels(width, true), width >= COMPACT_WIDTH);
            let margin = rail.margin;
            assert_eq!((margin.left, margin.right, margin.top), (inset, inset, top));
            let available =
                height - CAPTION_HEIGHT - STATUS_HEIGHT - f32::from(margin.top + margin.bottom);
            let gap = rail.row_gap(available, 8);
            let (visible, overflow) = tool_rail_viewport(available, rail.tile, gap, 8);
            assert_eq!(visible, rows as f32 * (tile + gap) - gap);
            assert_eq!(overflow, rows < 8);
        }
    }

    #[test]
    fn tool_rail_spacing_preserves_visible_tools_at_both_window_sizes() {
        for (height, labels, expected_gap, rows) in [
            (720.0 / 0.875, true, 8.0, 6),
            (720.0 / 0.875, false, 6.0, 8),
            (1080.0 / 1.125, true, 4.5, 8),
            (1080.0 / 1.125, false, 10.0, 8),
        ] {
            let rail = RailLayout::new(1500.0, labels);
            let available = height - CAPTION_HEIGHT - STATUS_HEIGHT
                - f32::from(rail.margin.top + rail.margin.bottom);
            let gap = rail.row_gap(available, 8);
            assert_eq!(gap, expected_gap);
            assert_eq!(
                tool_rail_viewport(available, rail.tile, gap, 8),
                (rows as f32 * (rail.tile + gap) - gap, rows < 8),
            );
            // Keep a custom rail fully visible even at its exact fit threshold.
            for count in 2..=12 {
                let exact = (rail.tile + 3.0) * count as f32 - 3.0;
                assert_eq!(rail.row_gap(exact, count), 3.0);
            }
        }
    }

    #[test]
    fn model_tabs_fit_every_label_in_one_row() {
        let ctx = Context::default();
        setup(&ctx);
        let english = ["Structure", "Layers", "Scenes", "Display"];
        let chinese = ["结构", "图层", "场景", "显示"];
        for (window, scale, expected) in [
            (1080.0, 0.875, 302.0),
            (1280.0, 0.875, 366.0),
            (1500.0, 1.0, 402.0),
            (1920.0, 1.125, 402.0),
        ] {
            ctx.set_pixels_per_point(scale);
            // Apply the zoom before supplying the actual panel bounds. egui
            // otherwise rescales the previous frame's default 10000-point screen.
            let _ = ctx.run(egui::RawInput::default(), |_| {});
            let width = inspector_width(window / scale);
            assert_eq!(width, expected);
            for labels in [english, chinese] {
                for preferred in [false, true] {
                    let show = inspector_labels(window / scale, preferred);
                    assert_eq!(show, preferred && width >= 366.0);
                    let mut previous = None;
                    for active in 0..4 {
                        let mut slots = [egui::Rect::NOTHING; 4];
                        let mut inset = 0.;
                        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 120.));
                        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                        let frame = ctx.run(input, |ctx| {
                            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                                let (strip, tabs, options, caption) =
                                    model_tabs(ui, show.then_some(labels));
                                assert_eq!(caption != SidebarTabCaption::Hidden, show);
                                assert!((strip.width() - width).abs() < 1., "{strip:?} vs {width}");
                                assert_eq!(strip.height(), VIEW_STRIP_HEIGHT);
                                assert_eq!(options.top(), strip.top());
                                assert_eq!(options.right(), strip.right());
                                assert!(options.width() >= 32.0);
                                assert!((tabs[3].right() - options.left()).abs() < 0.01);
                                if let SidebarTabCaption::Beside { inset: pad, .. } = caption {
                                    inset = pad;
                                }
                                slots = tabs;
                                for (index, rect) in tabs.into_iter().enumerate() {
                                    assert_eq!(rect.top(), strip.top());
                                    assert_eq!(rect.bottom(), strip.bottom());
                                    assert!(rect.width() >= SIDEBAR_TAB_LARGE_ICON);
                                    sidebar_tab_with_caption(
                                        ui,
                                        rect,
                                        ui.id().with(index),
                                        None,
                                        labels[index],
                                        index == active,
                                        caption,
                                    );
                                }
                            });
                        });
                        if let Some(old) = previous.replace(slots) {
                            assert_eq!(old, slots, "tab moved on selection");
                        }
                        for (label, slot) in labels.into_iter().zip(slots) {
                            let text = frame.shapes.iter().find_map(|entry| match &entry.shape {
                                egui::Shape::Text(t) if t.galley.text() == label => Some(t),
                                _ => None,
                            });
                            assert_eq!(text.is_some(), show, "{label} at {width}");
                            if let Some(text) = text {
                                let end = text.pos.x + text.galley.size().x;
                                assert!(text.pos.x >= slot.left() + SIDEBAR_TAB_ICON + 2.0);
                                assert!(end <= slot.right(), "{label} ends at {end} in {slot:?}");
                                let trailing = slot.right() - end;
                                assert!((trailing - inset).abs() < 4., "{label}: {inset} vs {trailing}");
                            }
                        }
                    }
                }
            }
        }
    }
}
