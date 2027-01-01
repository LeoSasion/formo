// SPDX-License-Identifier: GPL-3.0-or-later
//! Scale figures use the same upright image placement as imported cutouts.
use super::{Workbench, materials, project_store};
use crate::{api, chrome};
use eframe::egui::{self, Context, RichText, TextureHandle, Ui};
use formo_core::model::{Document, textures::Tile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, mpsc},
};

const ENGINEER: &str = "ingeniero";
const CUSTOM: &str = "custom";
const ORIGIN: [f64; 3] = [-0.65, -0.60, 0.];

#[derive(Deserialize)]
struct Person {
    key: &'static str,
    name: &'static str,
    height: f64,
}

fn people() -> &'static [Person] {
    static PEOPLE: OnceLock<Vec<Person>> = OnceLock::new();
    PEOPLE.get_or_init(|| {
        serde_json::from_str(include_str!("../../../resources/components/people.json"))
            .expect("bundled scale figure catalogue")
    })
}

// Bundle the assets with the executable. No runtime path from the manifest
// or the user's preferences is ever used to open a source file.
fn picture(key: &str) -> Option<&'static [u8]> {
    match key {
        "sumari" => Some(include_bytes!("../../../resources/components/sumari.png")),
        "ingeniero" => Some(include_bytes!(
            "../../../resources/components/ingeniero.png"
        )),
        "stallman" => Some(include_bytes!("../../../resources/components/stallman.png")),
        "torvalds" => Some(include_bytes!("../../../resources/components/torvalds.png")),
        "hawking" => Some(include_bytes!("../../../resources/components/hawking.png")),
        _ => None,
    }
}

pub(crate) fn decode_insert(bytes: &[u8], metres: [f64; 2]) -> Option<formo_api::TextureImage> {
    let tile = materials::load_image_tile(bytes, true).ok()?;
    Some(texture(&tile, metres))
}

pub(super) fn texture(tile: &Tile, metres: [f64; 2]) -> formo_api::TextureImage {
    use base64::Engine;
    formo_api::TextureImage {
        pixels: tile.pixels,
        metres,
        rgba: base64::engine::general_purpose::STANDARD.encode(&tile.rgba),
    }
}

pub(super) fn size([w, h]: [u32; 2], height: f64) -> [f64; 2] {
    [height * f64::from(w) / f64::from(h), height]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Custom {
    digest: [u8; 32],
    name: String,
    mm: u16,
}

impl Custom {
    fn document(
        &self,
        bytes: &[u8],
        units: Option<formo_api::DocumentUnits>,
    ) -> Result<Document, String> {
        let tile = materials::load_image_tile(bytes, true)?;
        let image = texture(&tile, size(tile.pixels, f64::from(self.mm) / 1000.));
        Document::with_scale_figure(units, self.name.clone(), image, ORIGIN)
            .map_err(|error| error.message)
    }

    fn path(&self, dir: &Path) -> PathBuf {
        let key: String = self.digest.iter().map(|b| format!("{b:02x}")).collect();
        dir.join("figures").join(key)
    }

    fn read(&self, dir: &Path) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let limit = materials::MAX_TILE_BYTES as u64;
        std::fs::File::open(self.path(dir))?
            .take(limit + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit || <[u8; 32]>::from(Sha256::digest(&bytes)) != self.digest {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    fn store(&self, dir: &Path, bytes: &[u8]) -> io::Result<()> {
        if <[u8; 32]>::from(Sha256::digest(bytes)) != self.digest {
            return Err(io::ErrorKind::InvalidData.into());
        }
        std::fs::create_dir_all(dir.join("figures"))?;
        match api::write_settings_if_current(&self.path(dir), bytes, None) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => self.read(dir).map(|_| ()),
            result => result,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Defaults {
    pub(crate) enabled: bool,
    pub(crate) pick: String,
    custom: Option<Custom>,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            enabled: false,
            pick: ENGINEER.into(),
            custom: None,
        }
    }
}

impl Defaults {
    pub(super) fn valid(&self) -> bool {
        self.pick.len() <= 64
            && self.custom.as_ref().is_none_or(|c| {
                (300..=3000).contains(&c.mm)
                    && !c.name.trim().is_empty()
                    && c.name.chars().count() <= 100
                    && !c.name.chars().any(char::is_control)
            })
    }

    fn bundled(&self) -> Result<(String, formo_api::TextureImage), String> {
        let person = people()
            .iter()
            .find(|p| p.key == self.pick)
            .or_else(|| people().iter().find(|p| p.key == ENGINEER))
            .ok_or("Missing scale figure")?;
        let tile = materials::load_tile(picture(person.key).ok_or("Missing scale figure image")?)?;
        Ok((
            person.name.into(),
            texture(&tile, size(tile.pixels, person.height)),
        ))
    }

    pub(crate) fn new_document(
        &self,
        units: Option<formo_api::DocumentUnits>,
    ) -> Result<(Document, bool), String> {
        let dir = (self.pick == CUSTOM)
            .then(project_store::data_folder)
            .and_then(Result::ok);
        self.document_in(dir.as_deref(), units)
    }

    fn document_in(
        &self,
        dir: Option<&Path>,
        units: Option<formo_api::DocumentUnits>,
    ) -> Result<(Document, bool), String> {
        // Old preferences can point to a missing image or dimensions that
        // cannot be stored precisely. Never rewrite the user's choice here.
        if self.pick == CUSTOM
            && let (Some(custom), Some(dir)) = (&self.custom, dir)
            && let Ok(bytes) = custom.read(dir)
            && let Ok(document) = custom.document(&bytes, units.clone())
        {
            return Ok((document, false));
        }
        let (name, image) = self.bundled()?;
        let document = Document::with_scale_figure(units, name, image, ORIGIN)
            .map_err(|error| error.message)?;
        Ok((document, self.pick == CUSTOM))
    }
}

type Portrait = (Arc<Tile>, TextureHandle);
type Load = (&'static str, Result<Arc<Tile>, String>);

#[derive(Default)]
pub(super) struct Gallery {
    loading: Option<mpsc::Receiver<Load>>,
    ready: std::collections::HashMap<&'static str, Portrait>,
    error: Option<String>,
}

impl Gallery {
    // Decode outside the UI thread. Closing the dialog releases the receiver.
    fn poll(&mut self, ctx: &Context, saved: Option<&Custom>) {
        #[cfg(any(test, feature = "qa-benchmark"))]
        if self.loading.is_none() {
            ctx.data_mut(|d| {
                for p in people() {
                    d.remove::<egui::Pos2>(egui::Id::new(("qa-figure", p.key)));
                }
            });
        }
        let rx = self.loading.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            let saved = saved.cloned();
            std::thread::spawn(move || {
                for person in people() {
                    let tile = picture(person.key)
                        .ok_or_else(|| "Missing image".to_string())
                        .and_then(materials::load_tile);
                    if tx.send((person.key, tile)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                if let Some(saved) = saved {
                    let tile = project_store::data_folder()
                        .and_then(|dir| saved.read(&dir))
                        .map_err(|e| e.to_string())
                        .and_then(|bytes| materials::load_image_tile(&bytes, true));
                    if tx.send((CUSTOM, tile)).is_ok() {
                        ctx.request_repaint();
                    }
                }
            });
            rx
        });
        for (key, result) in rx.try_iter() {
            match result {
                Ok(tile) => {
                    let handle = materials::tile_handle(ctx, &tile);
                    self.ready.insert(key, (tile, handle));
                }
                Err(_) if key == CUSTOM => {}
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        selected: Option<&str>,
        chinese: bool,
        saved: Option<&Custom>,
    ) -> Option<&'static Person> {
        self.poll(ui.ctx(), saved);
        let mut clicked = None;
        let gap = 12.;
        let count = people().len() as f32;
        let width = ((ui.available_width() - gap * (count - 1.) - 1.) / count)
            .clamp(78., 116.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
            for person in people() {
                let (rect, row) =
                    ui.allocate_exact_size(egui::vec2(width, 160.), egui::Sense::click());
                let on = selected == Some(person.key);
                let colors = chrome::colors(ui);
                let fill = if on {
                    colors.active
                } else if row.hovered() {
                    colors.hover
                } else {
                    colors.paper
                };
                ui.painter().rect(
                    rect,
                    4.,
                    fill,
                    (1., if on { colors.marker } else { colors.line }),
                    egui::StrokeKind::Inside,
                );
                let center = rect.center_top() + egui::vec2(0., 51.);
                if let Some((tile, handle)) = self.ready.get(person.key) {
                    let thumbnail = rect.shrink(2.).with_max_y(rect.top() + 99.);
                    ui.painter().rect_filled(thumbnail, 2., egui::Color32::WHITE);
                    let h = 89. * person.height as f32 / 1.78;
                    let w = h * tile.pixels[0] as f32 / tile.pixels[1] as f32;
                    ui.painter().image(
                        handle.id(),
                        egui::Rect::from_center_size(
                            center + egui::vec2(0., (89. - h) * 0.5),
                            egui::vec2(w, h),
                        ),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new(("qa-figure", person.key)), rect.center())
                    });
                    if row.clicked() {
                        clicked = Some(person);
                    }
                } else {
                    ui.painter().text(
                        center,
                        egui::Align2::CENTER_CENTER,
                        "…",
                        chrome::medium(16.),
                        chrome::colors(ui).muted,
                    );
                }
                let title = if chinese && person.key == ENGINEER {
                    "工程师"
                } else {
                    person.name
                };
                ui.painter().text(
                    center + egui::vec2(0., 66.),
                    egui::Align2::CENTER_CENTER,
                    title,
                    chrome::medium(14.),
                    chrome::colors(ui).ink,
                );
                ui.painter().text(
                    center + egui::vec2(0., 89.),
                    egui::Align2::CENTER_CENTER,
                    format!("{:.2} m", person.height),
                    egui::FontId::proportional(13.),
                    chrome::colors(ui).muted,
                );
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(chrome::colors(ui).error, error);
        }
        clicked
    }
}

impl Workbench {
    pub(super) fn figure_dialog(&mut self, ui: &mut Ui, gallery: &mut Gallery) -> bool {
        ui.set_width(chrome::dialog_width(ui.ctx(), 548.));
        chrome::dialog_title(ui, self.t("Insert scale figure", "插入比例人物"));
        ui.label(self.t(
            "Choose a figure, then click its base point in the model.",
            "选择人物，再在模型中单击落脚点。",
        ));
        ui.add_space(16.);
        let selected = egui::ScrollArea::vertical()
            .max_height((chrome::dialog_body_height(ui.ctx()) - 74.).max(80.))
            .auto_shrink([false, true])
            .show(ui, |ui| gallery.show(ui, None, self.chinese, None))
            .inner;
        if let Some(person) = selected
            && let Some((tile, handle)) = gallery.ready.get(person.key)
        {
            self.place_figure(person.name, person.height, tile.clone(), handle.clone());
            return true;
        }
        let mut cancel = false;
        chrome::dialog_actions(ui, |ui| {
            cancel = ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        cancel
    }
}

type CustomReply = Result<Option<(Custom, Vec<u8>, Arc<Tile>)>, String>;

#[derive(Default)]
pub(super) struct Editor {
    pub(super) defaults: Defaults,
    gallery: Gallery,
    original: Option<Custom>,
    picking: Option<mpsc::Receiver<CustomReply>>,
    pending: Option<Vec<u8>>,
    preview: Option<TextureHandle>,
    error: Option<String>,
}

fn decode_custom(file: api::PickedFile) -> CustomReply {
    let tile = materials::load_image_tile(&file.bytes, true)?;
    let name: String = Path::new(&file.name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    let custom = Custom {
        digest: Sha256::digest(&file.bytes).into(),
        name: if name.is_empty() {
            "Person".into()
        } else {
            name
        },
        mm: 1700,
    };
    Ok(Some((custom, file.bytes, tile)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figure_group(document: &Document) -> serde_json::Value {
        let fm: serde_json::Value = serde_json::from_slice(&document.export_fm()).unwrap();
        fm["scene"]["groups"][0].clone()
    }

    #[test]
    fn scale_figure_precision_rejection_precedes_save_and_old_settings_fall_back() {
        use image::ImageEncoder;
        let dir = tempfile::tempdir().unwrap();
        for width in [2, 2048] {
            let mut bytes = Vec::new();
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(&vec![255; width * 4], width as u32, 1, image::ExtendedColorType::Rgba8)
                .unwrap();
            let mut editor = Editor::default();
            editor.accept_custom(&Context::default(), decode_custom(api::PickedFile {
                name: "Person.png".into(),
                bytes: bytes.clone(),
                path: None,
            }));
            let custom = editor.defaults.custom.as_mut().unwrap();
            custom.mm = 2001;
            let path = custom.path(dir.path());
            let fallback = width == 2048;
            assert_eq!(editor.save(dir.path()).is_err(), fallback);
            assert_eq!(path.exists(), !fallback);
            if fallback {
                // Simulate a local copy saved before validation was added.
                editor.defaults.custom.as_ref().unwrap().store(dir.path(), &bytes).unwrap();
            }
            let original = editor.defaults.clone();
            let reopened = Editor::new(original.clone());
            assert_eq!(reopened.save(dir.path()).is_err(), fallback);
            let units: formo_api::DocumentUnits = serde_json::from_str(
                r#"{"length":"mm","precision":1}"#,
            ).unwrap();
            let (doc, warned) = reopened.defaults.document_in(Some(dir.path()), Some(units.clone())).unwrap();
            assert_eq!(warned, fallback);
            assert_eq!(doc.scenes().document_units, Some(units.clone()));
            assert_eq!(figure_group(&doc)["name"], if fallback { "Engineer" } else { "Person" });
            let mut invalid = units;
            invalid.length = "unsupported".into();
            assert!(reopened.defaults.document_in(Some(dir.path()), Some(invalid)).is_err());
            assert_eq!(reopened.defaults, original);
            assert_eq!(std::fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn scale_figure_dark_card_uses_paper_behind_the_caption_only() {
        let ctx = Context::default();
        chrome::setup(&ctx);
        chrome::InterfaceTheme::Dark.apply(&ctx);
        let mut gallery = Gallery::default();
        let (_, rx) = mpsc::channel();
        gallery.loading = Some(rx);
        let tile = materials::load_tile(&Workbench::test_stripe_png()).unwrap();
        let handle = materials::tile_handle(&ctx, &tile);
        gallery.ready.insert(ENGINEER, (tile, handle));
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                gallery.show(ui, None, false, None);
            });
        });
        let caption = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(text) if text.galley.text() == "Engineer" =>
                Some(text.pos + text.galley.size() * 0.5),
            _ => None,
        }).unwrap();
        let background = |pos| output.shapes.iter().rev().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.contains(pos) => Some(r.fill),
            _ => None,
        });
        assert_eq!(background(caption), Some(chrome::context_colors(&ctx).paper));
        assert_eq!(background(caption - egui::vec2(0., 60.)), Some(egui::Color32::WHITE));
    }

    #[test]
    fn scale_figure_catalogue_has_the_real_heights_and_keeps_pixels() {
        assert_eq!(people().len(), 5);
        for (person, expected) in people().iter().zip([1.68, 1.70, 1.78, 1.75, 1.35]) {
            let prefs = Defaults {
                enabled: true,
                pick: person.key.into(),
                custom: None,
            };
            let (name, image) = prefs.bundled().unwrap();
            assert_eq!(name, person.name);
            assert_eq!(image.metres[1], expected);
            assert!(Tile::from_image(image).unwrap().alpha);
        }
    }

    #[test]
    fn scale_figure_custom_is_local_only_on_save_and_missing_copy_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = Workbench::test_stripe_png();
        let ctx = Context::default();
        let mut editor = Editor::default();
        editor.accept_custom(
            &ctx,
            decode_custom(api::PickedFile {
                name: "My cutout.png".into(),
                bytes: bytes.clone(),
                path: None,
            }),
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        editor.defaults.pick = ENGINEER.into();
        assert!(editor.save(dir.path()).unwrap().custom.is_none());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        editor.defaults.pick = CUSTOM.into();
        editor.defaults.custom.as_mut().unwrap().mm = 1800;
        let (missing, fallback) = editor.defaults.document_in(Some(dir.path()), None).unwrap();
        assert!(fallback);
        assert_eq!(figure_group(&missing)["name"], "Engineer");
        let defaults = editor.save(dir.path()).unwrap();
        let again = editor.save(dir.path()).unwrap();
        assert_eq!(defaults, again);
        let (doc, fallback) = defaults.document_in(Some(dir.path()), None).unwrap();
        assert!(!fallback);
        let group = figure_group(&doc);
        assert_eq!(group["name"], "My cutout");
        assert_eq!(group["picture"]["u"][0], 3.6);
        assert_eq!(group["picture"]["v"][2], 1.8);
        assert_eq!(
            std::fs::read_dir(dir.path().join("figures"))
                .unwrap()
                .count(),
            1
        );
        let mut reopened = Editor::new(defaults.clone());
        reopened.accept_custom(&ctx, Err("invalid image".into()));
        assert_eq!(reopened.save(dir.path()).unwrap(), defaults);
        let path = defaults.custom.unwrap().path(dir.path());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        editor.defaults.custom.as_mut().unwrap().mm = 299;
        assert!(editor.save(dir.path()).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}

impl Editor {
    pub(super) fn new(defaults: Defaults) -> Self {
        Self {
            original: defaults.custom.clone(),
            defaults,
            ..Self::default()
        }
    }

    pub(super) fn save(&self, dir: &Path) -> io::Result<Defaults> {
        let mut defaults = self.defaults.clone();
        if defaults.pick != CUSTOM {
            defaults.custom = self.original.clone();
        }
        if !defaults.valid() || self.picking.is_some() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if defaults.pick == CUSTOM && (defaults.enabled || self.pending.is_some()) {
            let custom = defaults.custom.as_ref().ok_or(io::ErrorKind::InvalidInput)?;
            let stored;
            let bytes = if let Some(bytes) = &self.pending {
                bytes
            } else {
                stored = custom.read(dir)?;
                &stored
            };
            // Use the same placement and precision checks as New before
            // writing either the image or the preferences, even after a
            // height-only edit to a previously saved image.
            custom.document(bytes, None).map_err(io::Error::other)?;
            if self.pending.is_some() {
                custom.store(dir, bytes)?;
            }
        }
        Ok(defaults)
    }

    fn accept_custom(&mut self, ctx: &Context, result: CustomReply) {
        match result {
            Ok(Some((custom, bytes, tile))) => {
                self.defaults.custom = Some(custom);
                self.defaults.pick = CUSTOM.into();
                self.defaults.enabled = true;
                self.preview = Some(materials::tile_handle(ctx, &tile));
                self.pending = Some(bytes);
                self.error = None;
            }
            Ok(None) => {}
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, chinese: bool) {
        let t = |en, zh| if chinese { zh } else { en };
        if let Some(rx) = self.picking.as_ref() {
            match rx.try_recv() {
                Ok(reply) => {
                    self.picking = None;
                    self.accept_custom(ui.ctx(), reply);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.picking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.label(RichText::new(t("New documents", "新建文档")).font(chrome::medium(19.)));
        let _toggle = super::document_preferences::preference_checkbox(
            ui,
            &mut self.defaults.enabled,
            t("Start with a scale figure", "新建时放置比例人物"),
        );
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-figure-enabled"), _toggle.center()));
        ui.add_space(8.);
        if let Some(person) = self.gallery.show(
            ui,
            Some(&self.defaults.pick),
            chinese,
            self.original.as_ref(),
        ) {
            self.defaults.pick = person.key.into();
            self.defaults.enabled = true;
            self.error = None;
        }
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.picking.is_none(),
                    chrome::dialog_secondary(t("Choose image…", "选择图片…")),
                )
                .clicked()
            {
                let (tx, rx) = mpsc::channel();
                self.picking = Some(rx);
                let ctx = ui.ctx().clone();
                api::pick_assets(
                    t("Scale figure", "比例人物"),
                    &["png", "jpg", "jpeg", "webp"],
                    false,
                    Some(materials::MAX_TILE_BYTES),
                    move |files| {
                        let result = files.and_then(|files| match files.into_iter().next() {
                            Some(file) => decode_custom(file),
                            None => Ok(None),
                        });
                        let _ = tx.send(result);
                        ctx.request_repaint();
                    },
                );
            }
            if let Some(custom) = &mut self.defaults.custom {
                if let Some(image) = self
                    .preview
                    .as_ref()
                    .or_else(|| self.gallery.ready.get(CUSTOM).map(|p| &p.1))
                {
                    ui.image((image.id(), image.size_vec2().normalized() * 36.));
                }
                if ui
                    .selectable_label(self.defaults.pick == CUSTOM, t("Custom", "自定义"))
                    .clicked()
                {
                    self.defaults.pick = CUSTOM.into();
                    self.defaults.enabled = true;
                    self.error = None;
                }
                if self.defaults.pick == CUSTOM {
                    ui.add(
                        egui::TextEdit::singleline(&mut custom.name)
                            .desired_width(96.)
                            .char_limit(100),
                    );
                    ui.add(
                        egui::DragValue::new(&mut custom.mm)
                            .range(300..=3000)
                            .suffix(" mm"),
                    );
                }
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(chrome::colors(ui).error, e);
        } else {
            ui.weak(t(
                "Applies to new documents only. Custom images are copied locally.",
                "仅用于新建文档。自定义图片会在本机保存一份副本。",
            ));
        }
    }
}
