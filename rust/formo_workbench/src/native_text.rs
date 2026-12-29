// SPDX-License-Identifier: GPL-3.0-or-later
//! Only font discovery and shaping are desktop concerns. The kernel builds
//! both preview and committed geometry from the same normalized outlines.
use super::{Answer, Fields, Options, Params, Preview, Segments, SolidText, Workbench};
use crate::{api::Update, chrome};
use eframe::egui::{self, Context};
use fontdb::{Database, Family, Query, Style, Weight};
use formo_api::{TextGlyph, TextSettings};
use kurbo::{BezPath, PathEl};
use rustybuzz::{
    Face, UnicodeBuffer,
    ttf_parser::{GlyphId, OutlineBuilder},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

fn fonts() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        for bytes in [
            chrome::HAN_REGULAR,
            chrome::HAN_MEDIUM,
            chrome::INTER_MEDIUM,
        ] {
            db.load_font_source(fontdb::Source::Binary(Arc::new(bytes)));
        }
        db.load_system_fonts();
        db
    })
}
fn families() -> Vec<String> {
    fonts()
        .faces()
        .filter_map(|f| f.families.first().map(|v| v.0.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[derive(Default)]
struct Path(BezPath);
impl OutlineBuilder for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        self.0.quad_to((x as f64, y as f64), (a as f64, b as f64));
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, c: f32, d: f32) {
        self.0.curve_to(
            (x as f64, y as f64),
            (a as f64, b as f64),
            (c as f64, d as f64),
        );
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

fn shape(settings: &TextSettings) -> Result<Vec<TextGlyph>, String> {
    if settings.text.chars().count() > 120 || settings.text.chars().any(char::is_control) {
        return Err(
            "Use one line of up to 120 characters / 请输入一行不超过 120 个字符的文字".into(),
        );
    }
    let db = fonts();
    let id = db
        .query(&Query {
            families: &[Family::Name(&settings.font)],
            weight: if settings.bold {
                Weight::BOLD
            } else {
                Weight::NORMAL
            },
            style: if settings.italic {
                Style::Italic
            } else {
                Style::Normal
            },
            ..Default::default()
        })
        .ok_or("Font unavailable / 字体不可用")?;
    db.with_face_data(id, |bytes, index| shape_face(settings, bytes, index))
        .ok_or("Font unavailable / 字体不可用")?
}

/// Use the bundled fonts for line labels without scanning system fonts.
pub(crate) fn line_glyphs(text: &str) -> Result<Vec<TextGlyph>, String> {
    let settings = TextSettings {
        text: text.into(),
        font: "Inter".into(),
        bold: false,
        italic: false,
        height: 1.,
        thickness: 0.,
    };
    shape_face(&settings, chrome::INTER_MEDIUM, 0)
}

fn shape_face(settings: &TextSettings, bytes: &[u8], index: u32) -> Result<Vec<TextGlyph>, String> {
    let primary = Face::from_slice(bytes, index).ok_or("Unsupported font / 不支持此字体")?;
    let fallback = Face::from_slice(
        if settings.bold {
            chrome::HAN_MEDIUM
        } else {
            chrome::HAN_REGULAR
        },
        0,
    )
    .ok_or("Missing fallback font")?;
    if settings.text.is_empty() {
        return Ok(Vec::new());
    }
    // Resolve the complete line first. A single font can contain Latin, RTL
    // letters and digits with different visual directions. Keep cluster byte
    // offsets in the original text so letter groups retain logical ownership.
    let line = unicode_bidi::ParagraphBidiInfo::new(&settings.text, None);
    let (levels, spans) = line.visual_runs(0..settings.text.len());
    let mut runs = Vec::new();
    for span in spans {
        let rtl = levels[span.start].is_rtl();
        let first = runs.len();
        let mut start = span.start;
        let mut fallback_font = None;
        for (i, c) in settings.text[span.clone()].char_indices() {
            let missing = primary.glyph_index(c).is_none();
            if let Some(old) = fallback_font.replace(missing)
                && old != missing
            {
                let end = span.start + i;
                runs.push((start..end, old, rtl));
                start = end;
            }
        }
        if let Some(other) = fallback_font {
            runs.push((start..span.end, other, rtl));
        }
        if rtl {
            runs[first..].reverse();
        }
    }
    let mut pen = 0.;
    let mut glyphs: BTreeMap<usize, TextGlyph> = BTreeMap::new();
    let mut total = 0;
    for (span, other, rtl) in runs {
        let start = span.start;
        let face = if other { &fallback } else { &primary };
        let em = f64::from(face.units_per_em());
        let mut input = UnicodeBuffer::new();
        input.push_str(&settings.text[span]);
        // Directional isolates affect layout but have no drawable outline.
        // Let the shaper consume them before requesting glyph contours.
        input.set_flags(rustybuzz::BufferFlags::REMOVE_DEFAULT_IGNORABLES);
        input.set_direction(if rtl {
            rustybuzz::Direction::RightToLeft
        } else {
            rustybuzz::Direction::LeftToRight
        });
        input.guess_segment_properties();
        let output = rustybuzz::shape(face, &[], input);
        for (info, offset) in output.glyph_infos().iter().zip(output.glyph_positions()) {
            let owner = start + info.cluster as usize;
            let x = pen + f64::from(offset.x_offset) / em;
            let y = f64::from(offset.y_offset) / em;
            pen += f64::from(offset.x_advance) / em;
            let c = settings.text[owner..]
                .chars()
                .next()
                .ok_or("Missing character")?;
            if c.is_whitespace() {
                continue;
            }
            let mut path = Path::default();
            if info.glyph_id == 0
                || face
                    .outline_glyph(GlyphId(info.glyph_id as u16), &mut path)
                    .is_none()
            {
                return Err(format!("Missing outline / 缺少字形 {c}"));
            }
            let character = settings.text[..owner].chars().count();
            let row = glyphs.entry(character).or_insert_with(|| TextGlyph {
                character,
                contours: vec![],
            });
            let mut ring = Vec::new();
            let slant = if settings.italic && !face.is_italic() {
                0.21
            } else {
                0.
            };
            kurbo::flatten(path.0, em / 640., |el| match el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => {
                    let pt = [x + (p.x + p.y * slant) / em, y + p.y / em];
                    if ring.last() != Some(&pt) {
                        ring.push(pt);
                    }
                }
                PathEl::ClosePath => {
                    if ring.first() == ring.last() {
                        ring.pop();
                    }
                    if ring.len() >= 3 {
                        total += ring.len();
                        row.contours.push(std::mem::take(&mut ring));
                    }
                    ring.clear();
                }
                _ => unreachable!(),
            });
            if total > 8192 {
                return Err("Use fewer letters / 请减少文字数量".into());
            }
        }
    }
    Ok(glyphs.into_values().collect())
}

pub(super) struct Prepared {
    pub(super) settings: TextSettings,
    glyphs: Vec<TextGlyph>,
    edges: Segments,
}
fn prepare(settings: TextSettings) -> Result<Prepared, String> {
    let glyphs = shape(&settings)?;
    let edges = formo_core::model::text3d::preview(&settings, &glyphs)
        .map_err(|e| e.message)?
        .into_iter()
        .map(|edge| edge.map(|p| p.map(|x| x as f32)))
        .collect();
    Ok(Prepared {
        settings,
        glyphs,
        edges,
    })
}
#[cfg(all(test, windows))]
#[test]
fn mixed_direction_sign_preserves_number_order_and_logical_owners() {
    // Use the Windows Arial face, which covers both alphabets in a single run.
    let mut settings = TextSettings {
        text: "A אב Z".into(),
        font: "Arial".into(),
        bold: false,
        italic: false,
        height: 0.25,
        thickness: 0.04,
    };
    for (text, bold, expected) in [
        ("A אב Z", false, [0, 3, 2, 5].as_slice()),
        ("A \u{2067}אב\u{2069} Z", false, &[0, 4, 3, 7]),
        ("אב 12 A", false, &[6, 3, 4, 1, 0]),
        ("A אב 12 方", true, &[0, 5, 6, 3, 2, 8]),
    ] {
        settings.text = text.into();
        settings.bold = bold;
        let result = prepare(settings.clone()).unwrap();
        assert!(
            result
                .glyphs
                .windows(2)
                .all(|w| w[0].character < w[1].character)
        );
        let mut left: Vec<_> = result
            .glyphs
            .iter()
            .map(|glyph| {
                let x = glyph
                    .contours
                    .iter()
                    .flatten()
                    .map(|p| p[0])
                    .fold(f64::INFINITY, f64::min);
                (x, glyph.character)
            })
            .collect();
        left.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(
            left.iter().map(|p| p.1).collect::<Vec<_>>(),
            expected,
            "{text}"
        );
        assert!(!result.edges.is_empty());
    }
}

#[cfg(test)]
#[test]
fn native_lettering_fallback_italic_height_and_flat_preview() {
    let font = families()
        .into_iter()
        .find(|name| name.starts_with("Inter"))
        .expect("bundled Inter");
    let mut params = TextSettings {
        text: "B8 方".into(),
        font,
        bold: false,
        italic: true,
        height: 0.24,
        thickness: 0.,
    };
    let flat = prepare(params.clone()).unwrap();
    assert_eq!(
        flat.glyphs.iter().map(|g| g.character).collect::<Vec<_>>(),
        [0, 1, 3]
    );
    assert!(flat.glyphs[0].contours.len() >= 3);
    assert!(flat.edges.iter().flatten().all(|p| p[1] == 0.));
    let bounds = flat
        .edges
        .iter()
        .flatten()
        .fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], p| {
            [a.min(p[2]), b.max(p[2])]
        });
    assert!((bounds[1] - 0.24).abs() < 1e-6 && bounds[0].abs() < 1e-6);
    params.thickness = 0.065;
    let deep = prepare(params.clone()).unwrap();
    assert!(
        deep.edges
            .iter()
            .flatten()
            .any(|p| (p[1] + 0.065).abs() < 1e-6)
    );
    params.text = "X".repeat(121);
    assert!(prepare(params).is_err());
}

impl Preview {
    pub(super) fn native(mut data: Prepared) -> Self {
        Self {
            edges: std::mem::take(&mut data.edges),
            native: Some(data),
            token: String::new(),
            image: None,
        }
    }

    pub(super) fn draw_letters(&self, ui: &egui::Ui, area: egui::Rect) {
        let project = |[x, y, z]: [f32; 3]| egui::pos2(x + y * 0.38, -z - y * 0.25);
        let bounds = egui::Rect::from_points(
            &self
                .edges
                .iter()
                .flatten()
                .copied()
                .map(project)
                .collect::<Vec<_>>(),
        );
        let scale =
            ((area.width() - 22.) / bounds.width()).min((area.height() - 18.) / bounds.height());
        let painter = ui.painter().with_clip_rect(area);
        for &edge in &self.edges {
            painter.line_segment(
                edge.map(|p| area.center() + (project(p) - bounds.center()) * scale),
                egui::Stroke::new(1_f32, chrome::colors(ui).ink),
            );
        }
    }
}

impl SolidText {
    fn background(&self, ctx: &Context, job: impl FnOnce() -> Answer + Send + 'static) {
        let sender = self.messages.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if sender.send((generation, job())).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

impl Workbench {
    pub(super) fn native_text_options(&mut self, ctx: &Context, target: Option<&str>) {
        let params = target
            .and_then(|id| {
                self.outliner_groups
                    .iter()
                    .find(|r| r.id == id)?
                    .text_settings
                    .as_ref()
            })
            .map(|p| Params {
                text: p.text.clone(),
                font: p.font.clone(),
                height: p.height,
                thickness: p.thickness,
                bold: p.bold,
                italic: p.italic,
            });
        self.solid_text.background(ctx, move || {
            Answer::Options(Ok(Options {
                params,
                fonts: families(),
            }))
        });
    }
    pub(super) fn native_text_preview(&self, ctx: &Context, f: Fields) {
        let length = |s: &str| self.units.document.parse_native("length", s);
        let dims = length(&f.height).zip(length(&f.depth));
        self.solid_text.background(ctx, move || {
            let result = if let Some((height, thickness)) = dims {
                prepare(TextSettings {
                    text: f.text.trim().into(),
                    font: f.font.clone(),
                    bold: f.bold,
                    italic: f.italic,
                    height,
                    thickness,
                })
            } else {
                Err("Check height and depth / 请检查字高和厚度".into())
            };
            Answer::Native(f, result)
        });
    }
    pub(super) fn commit_text(
        &mut self,
        ctx: &Context,
        data: Prepared,
        origin: [f64; 3],
        normal: Option<[f64; 3]>,
        target: Option<String>,
    ) {
        let (Some(session), Some(base)) = (
            self.session.clone(),
            self.modeling.revision().map(String::from),
        ) else {
            return;
        };
        if self.busy || !self.edit_path.is_empty() {
            return;
        }
        let update = Update::Edited {
            select_result: true,
            line: false,
        };
        if let Some(id) = target {
            self.native_snapshot(
                ctx,
                crate::native::Job::ReplaceLetters {
                    session,
                    base,
                    id,
                    settings: data.settings,
                    glyphs: data.glyphs,
                },
                update,
            );
        } else {
            let mut request = formo_api::Request::new(formo_api::Action::Apply);
            request.base = Some(base);
            request.steps.push(formo_api::Step::SolidText {
                settings: data.settings,
                glyphs: data.glyphs,
                origin,
                normal,
                replace: None,
            });
            self.submit_native(ctx, request, update);
        }
    }
}
