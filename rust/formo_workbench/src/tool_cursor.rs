//! The same 32-point pointer and action point on both clients. Qt's
//! views/icons.py specifies hotspots in a 48-unit square; these are the
//! rounded logical coordinates. Precision badges leave the snap visible.
use super::{TapeMode, Tool, Workbench};
use crate::viewport::{ViewportCursor, ViewportTool};
use eframe::egui::{self, Context};
use std::sync::OnceLock;

#[derive(Default)]
pub(super) struct ModifierTap {
    down: bool,
    single: bool,
}

impl ModifierTap {
    // Qt changes the tool mode on press, including during a gesture.
    // A keyboard shortcut cancels that switch, a pointer click does not.
    pub(super) fn press_changed(
        &mut self,
        pressed: bool,
        mods: egui::Modifiers,
        events: &[egui::Event],
    ) -> bool {
        let began = !self.down && (mods.ctrl || pressed);
        let pending = began || self.single;
        let shortcut = pending
            && events.iter().any(|event| match event {
                egui::Event::Key {
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.ctrl,
                egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
                _ => false,
            });
        self.down = mods.ctrl;
        self.single = self.down && pending && !shortcut;
        began != shortcut
    }

    // Completing an edit must not treat the same held key as a new tap.
    pub(super) fn consume_hold(&mut self, down: bool) {
        self.down = down;
        self.single = false;
    }

    pub(super) fn released(
        &mut self,
        pressed: bool,
        mods: egui::Modifiers,
        events: &[egui::Event],
    ) -> bool {
        self.single_release(pressed, mods, events, false)
    }

    pub(super) fn single_release(
        &mut self,
        pressed: bool,
        mods: egui::Modifiers,
        events: &[egui::Event],
        alt: bool,
    ) -> bool {
        let held = |m: egui::Modifiers| if alt { m.alt } else { m.ctrl };
        // A press may already have been released when egui samples the frame.
        if (held(mods) || pressed) && !self.down {
            self.single = true;
        }
        if mods.shift
            || (if alt { mods.ctrl } else { mods.alt })
            || mods.mac_cmd
            || events.iter().any(|event| match event {
                egui::Event::Key {
                    pressed, modifiers, ..
                }
                | egui::Event::PointerButton {
                    pressed, modifiers, ..
                } => *pressed && held(*modifiers),
                egui::Event::MouseWheel { modifiers, .. } => held(*modifiers),
                egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => true,
                _ => false,
            })
        {
            self.single = false;
        }
        self.down = held(mods);
        !self.down && std::mem::take(&mut self.single)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Shape {
    Icon,
    Pencil,
    Target,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Cursor {
    key: &'static str,
    hot: [u8; 2],
    shape: Shape,
    plus: bool,
}

impl Cursor {
    fn icon(key: &'static str, hot: [u8; 2]) -> Self {
        Self {
            key,
            hot,
            shape: Shape::Icon,
            plus: false,
        }
    }

    fn pencil(key: &'static str) -> Self {
        Self {
            shape: Shape::Pencil,
            ..Self::icon(key, [4, 28])
        }
    }

    fn target(key: &'static str) -> Self {
        Self {
            shape: Shape::Target,
            ..Self::icon(key, [6, 26])
        }
    }

    fn plus(self, plus: bool) -> Self {
        Self { plus, ..self }
    }

    fn for_tool(
        tool: Tool,
        modifiers: egui::Modifiers,
        alternate: bool,
        tape: TapeMode,
    ) -> Option<Self> {
        let copy = alternate || (tool == Tool::Extrude && modifiers.ctrl);
        Some(match tool {
            Tool::Select => return None,
            Tool::Line => Self::icon("cursor_line", [4, 28]),
            Tool::Rectangle => Self::pencil(if alternate {
                "rectangle_center"
            } else {
                "rectangle"
            }),
            Tool::RotatedRectangle => Self::pencil("rotated_rect"),
            Tool::Circle => Self::pencil("circle").plus(alternate),
            Tool::GuideCircle => Self::pencil("circle").plus(true),
            Tool::Polygon => Self::pencil("polygon"),
            Tool::Arc => Self::pencil("arc3"),
            Tool::TwoPointArc => Self::pencil("arc"),
            Tool::CenterArc => Self::pencil("center_arc"),
            Tool::Pie => Self::pencil("pie"),
            Tool::Freehand => Self::pencil("freehand"),
            Tool::Protractor => Self::target("protractor").plus(!alternate),
            Tool::ChangeAxes => Self::target("axes"),
            Tool::Extrude => Self::target("cursor_pushpull").plus(copy),
            Tool::Move => Self::target("cursor_move").plus(copy),
            Tool::Rotate => Self::target("cursor_rotate").plus(copy),
            Tool::Scale => Self::target("cursor_scale"),
            Tool::Flip => Self::target("cursor_flip").plus(copy),
            Tool::Offset => Self::icon("cursor_offset", [2, 2]),
            Tool::Bevel => Self::target("cursor_fillet"),
            Tool::Erase => Self::icon("cursor_eraser", [11, 25]),
            Tool::Paint if modifiers.alt => Self::icon("cursor_eyedropper", [4, 28]),
            Tool::Paint => Self::icon("cursor_paint", [26, 27]),
            Tool::Tape => Self::icon("tape", [4, 23]).plus(tape.guides()),
            Tool::GuidePoint => Self::target("guide_point").plus(true),
            Tool::Orbit => Self::icon("orbit", [16, 16]),
            Tool::Pan => Self::icon("pan", [16, 16]),
            Tool::Zoom => Self::icon("zoom", [14, 14]),
            Tool::ZoomWindow => Self::icon("zoom_window", [14, 15]),
        })
    }

    fn svg(self) -> String {
        const INK: &str = "#181716";
        static CATALOG: OnceLock<serde_json::Value> = OnceLock::new();
        let catalog = CATALOG.get_or_init(|| {
            serde_json::from_str(include_str!("../../../resources/icons/glyphs.json"))
                .expect("FORMO glyph catalog")
        });
        let glyph = |key: &str, x: f32, y: f32, size: f32| {
            let key = catalog["aliases"][key].as_str().unwrap_or(key);
            let art = if key == "axes" {
                r#"<path d="M10 2v13l11 5M10 15l-7 5"/>"#
            } else {
                let parts = catalog["glyphs"][key].as_array().expect("cursor glyph");
                let i = if size < 18. { parts.len() - 1 } else { 0 };
                parts[i].as_str().expect("cursor artwork")
            }
            .replace("var(--paper)", "#fff")
            .replace("currentColor", INK);
            let scale = size / 24.;
            format!(r#"<g transform="translate({x} {y}) scale({scale})">{art}</g>"#)
        };
        let mut art = match self.shape {
            Shape::Icon if self.key == "tape" => {
                let tape = glyph("tape", 0., 0., 32.);
                format!(r#"<g transform="translate(32 0) scale(-1 1)">{tape}</g>"#)
            }
            Shape::Icon => glyph(self.key, 0., 0., 32.),
            Shape::Pencil => {
                let pencil = glyph("cursor_line", 0., 0., 32.);
                let badge = glyph(self.key, 14.67, 14.67, 16.96);
                format!("{pencil}{badge}")
            }
            Shape::Target => {
                // Keep a narrow sight around the exact hit point, leaving its
                // centre empty for model-space ticks, handles and inference.
                let badge = glyph(self.key, 7., 3., 21.);
                format!(r#"{badge}<path d="M1 26h2M9 26h2M6 21v2M6 29v2" stroke-width="1.4"/>"#)
            }
        };
        if self.plus {
            art.push_str(r##"<circle cx="26.5" cy="5.5" r="5" fill="#fff" stroke="none"/><path d="M23 5.5h7M26.5 2v7" stroke="#be430f" stroke-width="2.1"/>"##);
        }
        // One white silhouette, shared with all eight offsets. The halo keeps
        // dark ink visible on both dark model faces and the paper background.
        let mut halo = String::new();
        for x in -1..=1 {
            for y in -1..=1 {
                if x != 0 || y != 0 {
                    halo.push_str(&format!(r##"<use xlink:href="#ink" x="{x}" y="{y}"/>"##));
                }
            }
        }
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="32" height="32" viewBox="0 0 32 32"><defs><g id="ink" fill="none" stroke="{INK}" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round">{art}</g><filter id="halo" filterUnits="userSpaceOnUse" x="0" y="0" width="32" height="32"><feFlood flood-color="white" flood-opacity="0.9" result="white"/><feComposite in="white" in2="SourceAlpha" operator="in"/></filter></defs><g filter="url(#halo)">{halo}</g><use xlink:href="#ink"/></svg>"##
        )
    }
}

impl Workbench {
    pub(super) fn tool_cursor(&self, ctx: &Context, kind: ViewportCursor) -> Option<Cursor> {
        if self.confirm.is_some()
            || self.tools_open
            || self.dialog.is_some()
            || egui::Popup::is_any_open(ctx)
            || !ctx.input(|i| i.focused)
        {
            return None;
        }
        match kind {
            #[cfg(not(target_arch = "wasm32"))]
            ViewportCursor::TurnGrip => {}
            ViewportCursor::Orientation => return None,
            ViewportCursor::Pan => return Some(Cursor::icon("pan", [16, 16])),
            ViewportCursor::Orbit => return Some(Cursor::icon("orbit", [16, 16])),
            ViewportCursor::Tool => {}
        }
        // A pane divider or a view chip can overlap an otherwise active pane.
        if ctx.output(|o| o.cursor_icon != egui::CursorIcon::Default) {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use super::walkthrough::Mode;
            if self.walkthrough.open() {
                return Some(if self.walkthrough.active(Mode::Position) {
                    Cursor::icon("position_camera", [15, 29])
                } else if self.walkthrough.active(Mode::Look) {
                    Cursor::icon("look_around", [16, 17])
                } else if self.walkthrough.active(Mode::Walk) {
                    Cursor::icon("walk", [16, 16])
                } else {
                    Cursor::icon("first_person", [16, 16])
                });
            }
            if self.tracing_path() {
                return Some(Cursor::pencil("geopath"));
            }
            if self.terrain_viewport_tool().is_some() {
                return Some(Cursor::pencil(self.terrain_cursor()));
            }
        }
        // Temporary placement/edit tools own the pointer until completion
        // or Escape, even if the rail still shows the preceding tool.
        if self.reference_image.active() {
            return Some(Cursor::pencil("image"));
        }
        if self.north.active {
            return Some(Cursor::target("north"));
        }
        if self.follow_me.is_some() {
            return Some(Cursor::target("cursor_followme"));
        }
        if self.texture_position.open() {
            let dragging = ctx.input(|i| i.pointer.primary_down());
            return Some(Cursor::icon(
                if dragging {
                    "pointer_closed_hand"
                } else {
                    "pointer_open_hand"
                },
                [16, 16],
            ));
        }
        if self.precise_scale.is_some() {
            return Some(Cursor::target("cursor_scale"));
        }
        if self.solid_tools.is_open() || self.join_segments.open {
            // The viewport already paints a numbered solid-pick badge.
            return None;
        }
        if let Some(tool) = self.annotation_viewport_tool() {
            return Some(match tool {
                ViewportTool::Section { .. } => Cursor::target("section"),
                ViewportTool::SectionBox(..) => Cursor::target("section_box"),
                ViewportTool::Dimension { .. } => Cursor::icon("dimension", [8, 20]),
                ViewportTool::TextLabel { .. } => Cursor::target("text"),
                _ => return None,
            });
        }
        if self.solid_text_placement() {
            return Some(Cursor::target("text3d"));
        }
        if self.paste_pending || self.component_placement_active() {
            return Some(Cursor::target("cursor_move").plus(true));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(kind, ViewportCursor::TurnGrip) {
            return Some(Cursor::target("cursor_rotate").plus(self.alternate_mode));
        }
        let mut modifiers = ctx.input(|i| i.modifiers);
        if self.tool == Tool::Paint {
            modifiers.alt = self.sampling_paint(ctx);
        }
        Cursor::for_tool(
            self.tool,
            modifiers,
            self.alternate_mode,
            self.tape_mode,
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn raster(cursor: Cursor, side: u32) -> egui::ColorImage {
    let tree = resvg::usvg::Tree::from_str(&cursor.svg(), &Default::default()).expect("tool SVG");
    let mut pixels = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
    let scale = side as f32 / 32.;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    egui::ColorImage::from_rgba_premultiplied([side as usize; 2], pixels.data())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn set(ctx: &Context, cursor: Option<Cursor>) {
    let (Some(cursor), Some(pointer)) = (cursor, ctx.pointer_hover_pos()) else {
        return;
    };
    let density = ctx.pixels_per_point();
    let side = (32. * density).round().clamp(8., 256.) as u32;
    let id = egui::Id::new(("formo-tool-cursor", cursor));
    let texture = ctx
        .data(|d| d.get_temp::<egui::TextureHandle>(id))
        .filter(|t| t.size()[0] == side as usize)
        .unwrap_or_else(|| {
            let texture = ctx.load_texture(
                cursor.key,
                raster(cursor, side),
                egui::TextureOptions::NEAREST,
            );
            ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
            texture
        });
    let [x, y] = cursor.hot;
    let origin = (pointer * density - egui::vec2(x as f32, y as f32) * (side as f32 / 32.)).round()
        / density;
    let rect = egui::Rect::from_min_size(origin, egui::Vec2::splat(side as f32 / density));
    ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, id))
        .image(
            texture.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
    ctx.set_cursor_icon(egui::CursorIcon::None);
}

#[cfg(target_arch = "wasm32")]
pub(super) fn set(ctx: &Context, cursor: Option<Cursor>) {
    use wasm_bindgen::JsCast;
    let last = egui::Id::new("formo-active-cursor");
    if ctx.data(|d| d.get_temp::<Option<Cursor>>(last)) == Some(cursor) {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("formo"))
        .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    // The browser tracks the hardware pointer independently of WebGPU frame
    // rate. Remove the override when tool focus returns to egui chrome.
    let style = canvas.style();
    let changed = if let Some(cursor) = cursor {
        let css = ctx.data_mut(|d| {
            d.get_temp_mut_or_insert_with(egui::Id::new(cursor), || {
                let [x, y] = cursor.hot;
                format!(
                    r#"url("data:image/svg+xml,{}") {x} {y}, crosshair"#,
                    urlencoding::encode(&cursor.svg())
                )
            })
            .clone()
        });
        style.set_property("cursor", &css).is_ok()
    } else {
        style.remove_property("cursor").is_ok()
    };
    if changed {
        ctx.data_mut(|d| d.insert_temp(last, cursor));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use egui::Modifiers;

    #[test]
    fn line_alt_tap_releases_once_and_cancels_on_click_or_focus_loss() {
        let mut key = ModifierTap::default();
        for _ in 0..3 {
            assert!(!key.single_release(false, Modifiers::ALT, &[], true));
        }
        assert!(key.single_release(false, Modifiers::NONE, &[], true));
        assert!(!key.single_release(false, Modifiers::NONE, &[], true));
        let click = egui::Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::ALT,
        };
        assert!(!key.single_release(true, Modifiers::ALT, &[click], true));
        assert!(!key.single_release(false, Modifiers::NONE, &[], true));
        assert!(!key.single_release(true, Modifiers::ALT, &[], true));
        key.consume_hold(true);
        assert!(!key.single_release(false, Modifiers::NONE, &[], true));
    }

    #[test]
    fn fast_control_toggles_once_and_chords_do_not_toggle() {
        let mut key = ModifierTap::default();
        assert!(key.released(true, Modifiers::NONE, &[]));
        assert!(!key.released(false, Modifiers::NONE, &[]));
        assert!(!key.released(true, Modifiers::CTRL, &[]));
        assert!(key.released(false, Modifiers::NONE, &[]));
        let undo = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        let click = egui::Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::CTRL,
        };
        assert!(!key.released(true, Modifiers::NONE, &[undo]));
        assert!(!key.released(true, Modifiers::CTRL, &[click]));
        assert!(!key.released(false, Modifiers::NONE, &[]));
    }

    #[test]
    fn ctrl_toggles_on_press_and_reverts_only_for_shortcuts() {
        let mut ctrl = ModifierTap::default();
        let click = egui::Event::PointerButton {
            pos: egui::Pos2::ZERO,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::CTRL,
        };
        assert!(ctrl.press_changed(true, Modifiers::CTRL, &[click]));
        assert!(!ctrl.press_changed(false, Modifiers::CTRL, &[]));
        assert!(!ctrl.press_changed(false, Modifiers::NONE, &[]));
        assert!(ctrl.press_changed(true, Modifiers::NONE, &[]));
        let undo = egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        };
        assert!(!ctrl.press_changed(true, Modifiers::NONE, std::slice::from_ref(&undo)));
        assert!(ctrl.press_changed(true, Modifiers::CTRL, &[]));
        assert!(ctrl.press_changed(false, Modifiers::CTRL, &[undo]));
        assert!(!ctrl.press_changed(false, Modifiers::CTRL, &[egui::Event::Copy]));
        assert!(!ctrl.press_changed(false, Modifiers::NONE, &[]));
    }

    #[test]
    fn completing_an_edit_while_ctrl_is_down_does_not_rearm_it() {
        let mut ctrl = ModifierTap::default();
        assert!(ctrl.press_changed(true, Modifiers::CTRL, &[]));
        ctrl.consume_hold(true);
        assert!(!ctrl.press_changed(false, Modifiers::CTRL, &[]));
        assert!(!ctrl.press_changed(false, Modifiers::NONE, &[]));
        assert!(ctrl.press_changed(true, Modifiers::CTRL, &[]));
    }

    #[test]
    fn cursor_tracks_the_effective_operation() {
        let normal = |tool| Cursor::for_tool(tool, Modifiers::NONE, false, TapeMode::Lines);
        let alt = |tool| Cursor::for_tool(tool, Modifiers::ALT, true, TapeMode::Distance).unwrap();
        assert_eq!(normal(Tool::Select), None);
        assert_eq!(normal(Tool::Paint).unwrap().hot, [26, 27]);
        assert_eq!(alt(Tool::Paint).key, "cursor_eyedropper");
        assert_eq!(alt(Tool::Paint).hot, [4, 28]);
        assert_eq!(alt(Tool::Rectangle).key, "rectangle_center");
        assert!(alt(Tool::Circle).plus && !normal(Tool::Circle).unwrap().plus);
        assert_eq!(normal(Tool::Polygon), Some(alt(Tool::Polygon)));
        assert_eq!(normal(Tool::Offset).unwrap().hot, [2, 2]);
        for tool in [Tool::Move, Tool::Rotate, Tool::Flip, Tool::Extrude] {
            let ctrl = Cursor::for_tool(tool, Modifiers::CTRL, tool != Tool::Extrude, TapeMode::Lines).unwrap();
            assert_eq!(ctrl, alt(tool));
            assert!(ctrl.plus && !normal(tool).unwrap().plus);
        }
        for tool in [Tool::Protractor, Tool::Tape] {
            assert!(normal(tool).unwrap().plus && !alt(tool).plus);
        }
        assert!(normal(Tool::GuidePoint).unwrap().plus);
    }

    #[test]
    fn tool_art_rasterizes_with_ink_halo_and_unique_drawing_badges() {
        use Tool::*;
        let drawings = [
            Line,
            Rectangle,
            RotatedRectangle,
            Circle,
            Polygon,
            Arc,
            TwoPointArc,
            CenterArc,
            Pie,
            Freehand,
        ];
        let mut pencils = std::collections::HashSet::new();
        let tools = [
            Protractor, ChangeAxes, Extrude, Move, Rotate, Scale, Flip, Offset, Bevel, Erase,
            Paint, Tape, GuidePoint, Orbit, Pan, Zoom, ZoomWindow,
        ];
        let extra = [
            "cursor_followme",
            "north",
            "section",
            "section_box",
            "dimension",
            "text",
            "text3d",
            "position_camera",
            "walk",
            "look_around",
            "first_person",
            "pointer_open_hand",
            "pointer_closed_hand",
        ];
        for cursor in drawings
            .into_iter()
            .chain(tools)
            .flat_map(|tool| {
                [true, false].map(move |alt| {
                    let mods = if alt { Modifiers::ALT } else { Modifiers::NONE };
                    Cursor::for_tool(tool, mods, alt, TapeMode::Lines).unwrap()
                })
            })
            .chain(extra.map(|k| Cursor::icon(k, [16, 16])))
            .chain(
                [
                    "geopath",
                    "terrain_grid",
                    "terrain_deform",
                    "terrain_stamp",
                    "terrain_drape",
                    "terrain_height",
                    "image",
                ]
                .map(Cursor::pencil),
            )
        {
            let image = raster(cursor, 48);
            let count = |white: bool| {
                image
                    .pixels
                    .iter()
                    .filter(|p| p.a() > 160 && (p.r() > 155) == white)
                    .count()
            };
            assert!(count(false) > 15 && count(true) > 15, "{cursor:?}");
            if cursor.hot == [4, 28] && cursor.key != "cursor_eyedropper" {
                pencils.insert(image.pixels);
            }
        }
        // Include the centre-rectangle and guide-circle variants.
        assert_eq!(pencils.len(), drawings.len() + 2 + 7);
    }
}
