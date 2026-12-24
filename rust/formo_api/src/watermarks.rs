// SPDX-License-Identifier: GPL-3.0-or-later
//! Portable, ordered image layers. Pixel data is shared by its content key.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkLayer {
    #[default]
    Foreground,
    Background,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkPlacement {
    #[default]
    Positioned,
    Stretched,
    Tiled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Watermark {
    pub id: String,
    pub image_key: String,
    pub name: String,
    pub visible: bool,
    pub layer: WatermarkLayer,
    pub placement: WatermarkPlacement,
    pub anchor: u8,
    pub scale: u8,
    pub opacity: u8,
    pub keep_aspect: bool,
    pub create_mask: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WatermarkStack {
    pub visible: bool,
    pub marks: Vec<Watermark>,
}

impl Default for WatermarkStack {
    fn default() -> Self {
        Self {
            visible: true,
            marks: Vec::new(),
        }
    }
}
impl WatermarkStack {
    pub fn is_default(&self) -> bool {
        self.visible && self.marks.is_empty()
    }
}

pub type WatermarkImages = BTreeMap<String, Arc<String>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WatermarkBundle {
    pub stack: Arc<WatermarkStack>,
    pub images: WatermarkImages,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum WatermarkEdit {
    Import { name: String, png: Arc<String> },
    Update { mark: Watermark },
    Move { id: Option<String>, delta: i8 },
    Display { visible: bool },
    Remove { id: String },
}
