// SPDX-License-Identifier: GPL-3.0-or-later
//! Passive workbench display records for attachment-free IGZ files.
//! These stay at file precision. A renderer's flattened f32 HomeCamera
//! cannot round-trip the nested IGZ lens. No viewport or asset is loaded.
use serde::{Deserialize, Serialize};

/// The optional camera and pane records can be updated at save time without
/// touching the model or its history. Keep the full file precision here.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FileView {
    pub(in crate::model) camera: Option<Box<Camera>>,
    pub(in crate::model) views: Option<Box<Views>>,
}

impl FileView {
    pub(in crate::model) fn supported(&self) -> bool {
        self.camera.as_ref().is_none_or(|c| c.supported())
            && self.views.as_ref().is_none_or(|v| v.supported())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Camera {
    target: [f64; 3],
    distance: f64,
    yaw: f64,
    pitch: f64,
    fov_deg: f64,
    perspective: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    two_point: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lens: Option<Lens>,
}

impl Camera {
    pub(super) fn supported(&self) -> bool {
        self.distance > 0.
            && self.fov_deg > 0.
            && self.fov_deg < 180.
            && self
                .target
                .iter()
                .chain([&self.distance, &self.yaw, &self.pitch])
                .all(|n| n.abs() < 3e38)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Lens {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) shift_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) shift_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) pan_shift_x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) pan_shift_y: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) roll_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) clip_near: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) clip_far: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) frame_aspect: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) sensor: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) composition_guide: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::model) composition_turn: Option<u8>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Views {
    layout: Layout,
    columns: f64,
    rows: [f64; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    panes: Option<[Option<Pane>; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pane_styles: Option<NoOverrides>,
}

impl Views {
    pub(in crate::model) fn styles(&self) -> impl Iterator<Item = &formo_api::SceneStyle> {
        self.panes
            .iter()
            .flatten()
            .flatten()
            .filter_map(|p| p.style.as_ref())
    }

    pub(super) fn supported(&self) -> bool {
        self.rows
            .iter()
            .chain([&self.columns])
            .all(|&n| n > 0. && n < 1.)
            && self.panes.as_ref().is_none_or(|panes| {
                panes
                    .iter()
                    .flatten()
                    .all(|p| p.camera.supported() && p.style.is_none_or(|s| s.supported()))
            })
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    Single,
    Two,
    TwoStacked,
    TwoWide,
    Three,
    ThreeMirror,
    Four,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Pane {
    camera: Camera,
    locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<formo_api::SceneStyle>,
}

// Style overrides may reference resources. Only the ordinary empty object
// can be carried without an asset resolver.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct NoOverrides {}
