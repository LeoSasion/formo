// SPDX-License-Identifier: GPL-3.0-or-later
//! Immutable PNG originals shared across live panes and named scenes.
use super::{fail, scenes::Book, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use formo_api::{
    Failure, Watermark, WatermarkBundle, WatermarkEdit, WatermarkImages, WatermarkLayer,
    WatermarkStack,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io::Cursor, sync::Arc};
use uuid::Uuid;

pub const MAX_SIDE: u32 = 4096;
pub const MAX_PIXELS: usize = 4096 * 4096;
const MAX_ENCODED: usize = 32 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deck {
    pub panes: [Arc<WatermarkStack>; 4],
    pub images: WatermarkImages,
}

fn invalid() -> Failure {
    Failure::new(
        "watermarks",
        "Check watermark layers, images and display limits.",
    )
}

fn key(png: &str) -> String {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, png.as_bytes())
        .simple()
        .to_string()
}

fn check_budget(images: &WatermarkImages) -> Result<()> {
    let mut bytes = 0;
    let mut pixels = 0;
    for data in images.values() {
        bytes += data.len();
        if bytes > MAX_ENCODED {
            return Err(invalid());
        }
        // Inspect dimensions before decompressing any image in the deck.
        let header = STANDARD
            .decode(data.get(..32).ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if header.len() != 24 || &header[12..16] != b"IHDR" {
            return Err(invalid());
        }
        let w = u32::from_be_bytes(header[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(header[20..24].try_into().unwrap());
        if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
            return Err(invalid());
        }
        pixels += (w * h) as usize;
        if pixels > MAX_PIXELS {
            return Err(invalid());
        }
    }
    Ok(())
}

fn check_png(encoded: &str) -> Result<()> {
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid())?;
    let mut reader = png::Decoder::new(Cursor::new(bytes))
        .read_info()
        .map_err(|_| invalid())?;
    let meta = reader.info();
    if meta.bit_depth != png::BitDepth::Eight
        || meta.color_type != png::ColorType::Rgba
        || meta.animation_control.is_some()
        || meta.width > MAX_SIDE
        || meta.height > MAX_SIDE
    {
        return Err(invalid());
    }
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= MAX_PIXELS * 4)
        .ok_or_else(invalid)?;
    let mut rgba = vec![0; size];
    reader.next_frame(&mut rgba).map_err(|_| invalid())?;
    reader.finish().map_err(|_| invalid())?;
    Ok(())
}

pub fn validate_images(images: &WatermarkImages) -> Result<()> {
    check_budget(images)?;
    for (id, png) in images {
        if key(png) != *id {
            return Err(invalid());
        }
        check_png(png)?;
    }
    Ok(())
}

pub fn validate_stack(stack: &WatermarkStack, images: &WatermarkImages) -> Result<()> {
    let mut ids = HashSet::new();
    if stack.marks.len() > 64
        || !stack.marks.iter().all(|m| {
            m.id.len() == 32
                && Uuid::parse_str(&m.id).is_ok()
                && ids.insert(&m.id)
                && m.name.chars().count() <= 120
                && !m.name.chars().any(char::is_control)
                && images.contains_key(&m.image_key)
                && m.anchor <= 8
                && (1..=200).contains(&m.scale)
                && m.opacity <= 100
        })
    {
        return Err(invalid());
    }
    Ok(())
}

impl Deck {
    pub fn empty(&self) -> bool {
        self.images.is_empty() && self.panes.iter().all(|p| p.is_default())
    }

    pub fn bundle(&self, pane: usize) -> WatermarkBundle {
        let stack = self.panes[pane].clone();
        let images = stack
            .marks
            .iter()
            .map(|m| (m.image_key.clone(), self.images[&m.image_key].clone()))
            .collect();
        WatermarkBundle { stack, images }
    }

    pub(super) fn install(&mut self, pane: usize, bundle: WatermarkBundle) -> Result<()> {
        validate_images(&bundle.images)?;
        validate_stack(&bundle.stack, &bundle.images)?;
        for (id, png) in bundle.images {
            self.store(id, png)?;
        }
        *self.panes.get_mut(pane).ok_or_else(invalid)? = bundle.stack;
        Ok(())
    }

    fn store(&mut self, id: String, png: Arc<String>) -> Result<()> {
        if let Some(existing) = self.images.get(&id) {
            if *existing != png {
                return fail("watermarks", "Conflicting watermark image.");
            }
        } else {
            self.images.insert(id, png);
        }
        Ok(())
    }

    pub(super) fn edit(&mut self, pane: usize, edit: WatermarkEdit) -> Result<()> {
        use WatermarkEdit::*;
        use WatermarkLayer::*;
        let mut stack = self.panes.get(pane).ok_or_else(invalid)?.clone();
        let next = Arc::make_mut(&mut stack);
        let marks = &mut next.marks;
        match edit {
            Import { name, png } => {
                if png.len() > MAX_ENCODED {
                    return Err(invalid());
                }
                let image_key = key(&png);
                if !self.images.contains_key(&image_key) {
                    check_png(&png)?;
                }
                self.store(image_key.clone(), png)?;
                marks.insert(
                    0,
                    Watermark {
                        id: Uuid::new_v4().simple().to_string(),
                        image_key,
                        name,
                        visible: true,
                        layer: Foreground,
                        placement: Default::default(),
                        anchor: 8,
                        scale: 25,
                        opacity: 100,
                        keep_aspect: true,
                        create_mask: false,
                    },
                );
            }
            Display { visible } => next.visible = visible,
            Update { mark } => {
                let current = marks
                    .iter_mut()
                    .find(|m| m.id == mark.id && m.image_key == mark.image_key)
                    .ok_or_else(invalid)?;
                *current = mark;
            }
            Remove { id } => {
                let i = marks.iter().position(|m| m.id == id).ok_or_else(invalid)?;
                marks.remove(i);
            }
            Move { id, delta } => {
                if !matches!(delta, -1 | 1) {
                    return Err(invalid());
                }
                // None is the model row. Crossing it changes the side of a mark.
                let mut rows: Vec<_> = marks
                    .iter()
                    .filter(|m| m.layer == Foreground)
                    .map(Some)
                    .chain(std::iter::once(None))
                    .chain(marks.iter().filter(|m| m.layer == Background).map(Some))
                    .collect();
                let i = rows
                    .iter()
                    .position(|m| m.map(|m| &m.id) == id.as_ref())
                    .ok_or_else(invalid)?;
                if let Some(j) = i
                    .checked_add_signed(delta.into())
                    .filter(|&j| j < rows.len())
                {
                    rows.swap(i, j);
                    let mut side = Foreground;
                    *marks = rows
                        .into_iter()
                        .filter_map(|row| match row {
                            Some(m) => Some(Watermark {
                                layer: side,
                                ..m.clone()
                            }),
                            None => {
                                side = Background;
                                None
                            }
                        })
                        .collect();
                }
            }
        }
        validate_stack(&stack, &self.images)?;
        self.panes[pane] = stack;
        Ok(())
    }
}

impl Book {
    pub(super) fn has_watermarks(&self) -> bool {
        !self.watermarks.empty() || self.views.iter().any(|v| !v.watermarks.is_default())
    }

    fn watermark_stacks(&self) -> impl Iterator<Item = &WatermarkStack> {
        self.watermarks
            .panes
            .iter()
            .chain(self.views.iter().map(|v| &v.watermarks))
            .map(AsRef::as_ref)
    }

    pub(super) fn trim_images(&mut self) {
        let keys: HashSet<_> = self
            .watermark_stacks()
            .flat_map(|s| s.marks.iter().map(|m| m.image_key.clone()))
            .collect();
        self.watermarks.images.retain(|key, _| keys.contains(key));
    }

    pub(super) fn validate_watermarks(&self) -> Result<()> {
        let images = &self.watermarks.images;
        check_budget(images)?;
        let mut used = HashSet::new();
        for s in self.watermark_stacks() {
            validate_stack(s, images)?;
            used.extend(s.marks.iter().map(|m| &m.image_key));
        }
        if used.len() != images.len() {
            return Err(invalid());
        }
        Ok(())
    }
}
