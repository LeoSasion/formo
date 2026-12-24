// SPDX-License-Identifier: GPL-3.0-or-later
//! Native import runs on the file chooser worker. Only canonical pixels enter the document.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use formo_api::{Action, SceneEdit, Step, WatermarkEdit};
use image::{ImageDecoder, ImageFormat, ImageReader};
use std::{io::Cursor, path::Path};

#[derive(PartialEq)]
pub(super) struct Target {
    session: String,
    base: String,
    path: Vec<String>,
    pane: usize,
}

impl Target {
    pub(super) fn same_pane(&self, app: &Workbench) -> bool {
        app.session.as_ref() == Some(&self.session)
            && app.viewport.slot() == self.pane
            && app.python_console.edit_ids == self.path
    }
}

pub(super) struct Removal {
    target: Target,
    id: String,
    name: String,
}

pub(super) fn normalize(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() > 32 * 1024 * 1024 {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp | ImageFormat::WebP
    ) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(formo_core::model::watermarks::MAX_SIDE);
    limits.max_image_height = limits.max_image_width;
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let rgba = image.into_rgba8();
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, rgba.width(), rgba.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba.as_raw()).ok()?;
        writer.finish().ok()?;
    }
    Some(bytes)
}

pub(super) fn thumbnail(png: &str) -> Option<ThumbnailImage> {
    let bytes = STANDARD.decode(png).ok()?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .ok()?
        .thumbnail(128, 128);
    Some(ThumbnailImage {
        size: [image.width() as usize, image.height() as usize],
        rgba: image.into_rgba8().into_raw(),
        textures: Default::default(),
    })
}

#[cfg(test)]
#[test]
fn native_watermark_import_formats_limits_and_alpha() {
    use image::{Rgb, RgbImage};
    for format in [
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::WebP,
        ImageFormat::Bmp,
    ] {
        let mut buf = Cursor::new(Vec::new());
        RgbImage::from_pixel(8, 3, Rgb([72, 130, 175]))
            .write_to(&mut buf, format)
            .unwrap();
        let png = normalize(buf.get_ref()).unwrap();
        let pixels = image::load_from_memory_with_format(&png, ImageFormat::Png)
            .unwrap()
            .into_rgba8();
        assert_eq!(pixels.dimensions(), (8, 3));
        assert!(pixels.pixels().all(|p| p.0[3] == 255));
    }
    let mut buf = Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(2, 4, image::Rgba([42, 51, 79, 86]))
        .write_to(&mut buf, ImageFormat::Png)
        .unwrap();
    let bytes = normalize(buf.get_ref()).unwrap();
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .into_rgba8()
            .get_pixel(0, 0)
            .0,
        [42, 51, 79, 86]
    );
    let mut huge = Cursor::new(Vec::new());
    RgbImage::new(4097, 1)
        .write_to(&mut huge, ImageFormat::Png)
        .unwrap();
    assert!(normalize(huge.get_ref()).is_none());
    assert!(normalize(b"oops").is_none());
}

fn edited() -> Update {
    Update::Edited {
        select_result: false,
        line: false,
    }
}

impl Workbench {
    pub(super) fn watermark_target(&self) -> Option<Target> {
        Some(Target {
            session: self.session.clone()?,
            base: self.modeling.revision()?.to_owned(),
            path: self.python_console.edit_ids.clone(),
            pane: self.viewport.slot(),
        })
    }

    fn submit_watermark(&mut self, ctx: &Context, edit: WatermarkEdit, update: Update) {
        let mut request = formo_api::Request::new(Action::Apply);
        request.steps.push(Step::EditScene {
            edit: SceneEdit::Watermarks {
                pane: self.viewport.slot(),
                edit,
            },
        });
        self.submit_native(ctx, request, update);
    }

    pub(in crate::app) fn import_native_watermark(
        &mut self,
        ctx: &Context,
        name: &str,
        png: &[u8],
    ) {
        let name = Path::new(name)
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Watermark")
            .chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect();
        self.appearance.watermarks.importing = true;
        self.submit_watermark(
            ctx,
            WatermarkEdit::Import {
                name,
                png: STANDARD.encode(png).into(),
            },
            edited(),
        );
    }

    fn watermark_change(&self, c: &Value) -> Option<WatermarkEdit> {
        Some(match c["op"].as_str()? {
            "watermark_display" => WatermarkEdit::Display {
                visible: c["visible"].as_bool()?,
            },
            "watermark_move" => WatermarkEdit::Move {
                id: serde_json::from_value(c.get("id")?.clone()).ok()?,
                delta: c["delta"].as_i64()?.try_into().ok()?,
            },
            "watermark_update" => {
                let m = self
                    .native_marks()
                    .stack
                    .marks
                    .iter()
                    .find(|m| c["id"] == m.id)?;
                let mut data = json!(m);
                for (k, v) in c["watermark"].as_object()? {
                    if matches!(k.as_str(), "id" | "image_key") {
                        return None;
                    }
                    data[k] = v.clone();
                }
                WatermarkEdit::Update {
                    mark: serde_json::from_value(data).ok()?,
                }
            }
            _ => return None,
        })
    }

    pub(in crate::app) fn edit_native_watermark(
        &mut self,
        ctx: &Context,
        c: &Value,
        update: Update,
    ) {
        if let Some(change) = self.watermark_change(c) {
            self.submit_watermark(ctx, change, update);
        } else {
            self.error = Some(
                self.t("Check the selected watermark.", "请检查所选水印。")
                    .into(),
            );
        }
    }

    pub(in crate::app) fn confirm_watermark_removal(&mut self, c: &Value) {
        if let Some(target) = self.watermark_target()
            && let Some(m) = self
                .native_marks()
                .stack
                .marks
                .iter()
                .find(|m| c["id"] == m.id)
        {
            self.appearance.watermarks.removal = Some(Removal {
                target,
                id: m.id.clone(),
                name: m.name.clone(),
            });
        }
    }

    pub(in crate::app::appearance) fn watermark_removal_dialog(&mut self, ctx: &Context) -> bool {
        let Some(pending) = self.appearance.watermarks.removal.take() else {
            return false;
        };
        if self.watermark_target().as_ref() != Some(&pending.target) {
            return true;
        }
        let mut delete = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "remove watermark", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 368.0));
            chrome::dialog_title(ui, self.t("Delete watermark", "删除水印"));
            let name = &pending.name;
            ui.label(if self.chinese {
                format!("从当前视口删除水印「{name}」？")
            } else {
                format!("Delete “{name}” from this viewport?")
            });
            chrome::dialog_actions(ui, |ui| {
                delete = ui
                    .add_enabled(!self.busy, chrome::dialog_primary(self.t("Delete", "删除")))
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if !cancel && !modal.should_close() {
            if delete {
                let Target {
                    session,
                    base,
                    path,
                    pane,
                } = pending.target;
                self.native_snapshot(
                    ctx,
                    crate::native::Job::ConfirmedWatermark {
                        session,
                        base,
                        path,
                        pane,
                        id: pending.id,
                    },
                    edited(),
                );
            } else {
                self.appearance.watermarks.removal = Some(pending);
            }
        }
        true
    }
}
