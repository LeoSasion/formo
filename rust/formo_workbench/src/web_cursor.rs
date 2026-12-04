use std::cell::{Cell, LazyCell};

use serde_json::Value;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cursor {
    Select,
    Orientation,
    Line,
    Rectangle,
    Circle,
    Polygon,
    Arc,
    Extrude,
    Move,
    Rotate,
    Scale,
    Offset,
    Erase,
    Paint,
    Eyedropper,
    Tape,
    TapeGuides,
    GuidePoint,
    Orbit,
    Pan,
    Zoom,
    ZoomWindow,
}

const CURSORS: [Cursor; 22] = [
    Cursor::Select,
    Cursor::Orientation,
    Cursor::Line,
    Cursor::Rectangle,
    Cursor::Circle,
    Cursor::Polygon,
    Cursor::Arc,
    Cursor::Extrude,
    Cursor::Move,
    Cursor::Rotate,
    Cursor::Scale,
    Cursor::Offset,
    Cursor::Erase,
    Cursor::Paint,
    Cursor::Eyedropper,
    Cursor::Tape,
    Cursor::TapeGuides,
    Cursor::GuidePoint,
    Cursor::Orbit,
    Cursor::Pan,
    Cursor::Zoom,
    Cursor::ZoomWindow,
];
const GLYPHS: &str = include_str!("../../../resources/icons/glyphs.json");
const INK: &str = "#181716";

thread_local! {
    static LAST_CURSOR: Cell<Option<Cursor>> = const { Cell::new(None) };
    static ART: LazyCell<[String; CURSORS.len()]> = LazyCell::new(|| {
        let catalog: Value = serde_json::from_str(GLYPHS).expect("valid FORMO glyph catalog");
        CURSORS.map(|cursor| cursor_art(&catalog, cursor))
    });
}

pub(crate) fn set(cursor: Option<Cursor>) {
    LAST_CURSOR.with(|last| {
        if last.get() == cursor {
            return;
        }
        let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("formo"))
            .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            return;
        };
        // eframe changes the body cursor on each frame. Only the modeling
        // viewport supplies an explicit canvas override, so chrome can inherit.
        let style = canvas.style();
        let changed = match cursor {
            None => style.remove_property("cursor").is_ok(),
            Some(cursor) => {
                ART.with(|art| style.set_property("cursor", &art[cursor as usize]).is_ok())
            }
        };
        if changed {
            last.set(cursor);
        }
    });
}

fn cursor_art(catalog: &Value, cursor: Cursor) -> String {
    let (key, hot, fallback) = match cursor {
        Cursor::Zoom => ("zoom", [16, 16], "zoom-in"),
        Cursor::ZoomWindow => ("zoom_window", [16, 16], "zoom-in"),
        Cursor::Select => return "default".into(),
        Cursor::Orientation => return "pointer".into(),
        Cursor::Line => ("cursor_line", [4, 28], "crosshair"),
        Cursor::Rectangle => ("rectangle", [4, 28], "crosshair"),
        Cursor::Circle => ("circle", [4, 28], "crosshair"),
        Cursor::Polygon => ("polygon", [4, 28], "crosshair"),
        Cursor::Arc => ("arc3", [4, 28], "crosshair"),
        Cursor::Extrude => ("cursor_pushpull", [16, 16], "ns-resize"),
        Cursor::Move => ("cursor_move", [16, 16], "move"),
        Cursor::Rotate => ("cursor_rotate", [16, 16], "crosshair"),
        Cursor::Scale => ("cursor_scale", [16, 16], "nwse-resize"),
        Cursor::Offset => ("offset", [2, 2], "crosshair"),
        Cursor::Erase => ("cursor_eraser", [11, 25], "crosshair"),
        Cursor::Paint => ("cursor_paint", [26, 27], "crosshair"),
        Cursor::Eyedropper => ("cursor_eyedropper", [4, 28], "crosshair"),
        Cursor::Tape | Cursor::TapeGuides => ("tape", [4, 23], "crosshair"),
        Cursor::GuidePoint => ("guide_point", [16, 16], "crosshair"),
        Cursor::Orbit => ("orbit", [16, 16], "grab"),
        Cursor::Pan => ("pan", [16, 16], "grabbing"),
    };
    let art = match cursor {
        Cursor::Rectangle | Cursor::Circle | Cursor::Polygon | Cursor::Arc => {
            let pencil = glyph(catalog, "cursor_line", 0.0, 32.0);
            let badge = glyph(catalog, key, 22.0 * 2.0 / 3.0, 16.96);
            format!("{pencil}{badge}")
        }
        Cursor::Tape | Cursor::TapeGuides => {
            let tape = glyph(catalog, key, 0.0, 32.0);
            let guides = if cursor == Cursor::TapeGuides {
                r##"<path d="M22.667 4h6.666M26 .667v6.666" stroke="#181716" stroke-width="2.667" stroke-linecap="round"/>"##
            } else {
                ""
            };
            format!(r#"<g transform="translate(32 0) scale(-1 1)">{tape}</g>{guides}"#)
        }
        _ => glyph(catalog, key, 0.0, 32.0),
    };
    cursor_url(&art, hot, fallback)
}

fn glyph(catalog: &Value, key: &str, origin: f64, size: f64) -> String {
    let key = catalog["aliases"][key].as_str().unwrap_or(key);
    let art = catalog["glyphs"][key][0]
        .as_str()
        .expect("cursor artwork exists in the shared FORMO glyph catalog")
        .replace("var(--paper)", "#ffffff")
        .replace("currentColor", INK);
    format!(
        r#"<svg x="{origin}" y="{origin}" width="{size}" height="{size}" viewBox="0 0 24 24" fill="none" stroke="{INK}" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round">{art}</svg>"#
    )
}

fn cursor_url(art: &str, [x, y]: [u8; 2], fallback: &str) -> String {
    // Qt draws an eight-neighbor, one-pixel white silhouette behind the ink.
    let mut halo = String::new();
    for (dx, dy) in [
        (-1, -1),
        (-1, 0),
        (-1, 1),
        (0, -1),
        (0, 1),
        (1, -1),
        (1, 0),
        (1, 1),
    ] {
        halo.push_str(&format!(
            r##"<use href="#art" x="{dx}" y="{dy}" filter="url(#halo)"/>"##
        ));
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32"><defs><g id="art">{art}</g><filter id="halo" x="0" y="0" width="32" height="32" filterUnits="userSpaceOnUse"><feFlood flood-color="#ffffff" flood-opacity="0.882" result="white"/><feComposite in="white" in2="SourceAlpha" operator="in"/></filter></defs>{halo}<use href="#art"/></svg>"##
    );
    format!(
        r#"url("data:image/svg+xml,{}") {x} {y}, {fallback}"#,
        urlencoding::encode(&svg)
    )
}
