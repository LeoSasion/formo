// SPDX-License-Identifier: GPL-3.0-or-later
//! Named views belong to the document. Camera values use the same world
//! metres and radians as the viewport, independent of the input unit.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Display and bare keyboard input preferences. Recipe coordinates always use Request::unit.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentUnits {
    pub length: String,
    pub precision: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimal: Option<String>,
}

impl DocumentUnits {
    pub const LENGTHS: &'static [&'static str] = &[
        "m",
        "cm",
        "mm",
        "in",
        "ft",
        "ft-in",
        "in-frac",
        "ft-in-frac",
    ];
    pub const AREAS: &'static [&'static str] =
        &["mm2", "cm2", "m2", "ha", "in2", "ft2", "yd2", "acre"];
    pub const VOLUMES: &'static [&'static str] = &["cm3", "l", "m3", "in3", "ft3", "yd3", "gal"];
    pub const ANGLES: &'static [&'static str] = &["deg", "rad", "grad"];

    pub fn supported(&self) -> bool {
        let optional = |code: Option<&str>, options: &[&str]| {
            code.is_none_or(|c| c == "auto" || options.contains(&c))
        };
        Self::LENGTHS.contains(&self.length.as_str())
            && optional(self.area.as_deref(), Self::AREAS)
            && optional(self.volume.as_deref(), Self::VOLUMES)
            && self
                .angle
                .as_deref()
                .is_none_or(|c| Self::ANGLES.contains(&c))
            && self
                .decimal
                .as_deref()
                .is_none_or(|d| matches!(d, "." | ","))
            && self.precision <= 6
            && [
                self.area_precision,
                self.volume_precision,
                self.angle_precision,
            ]
            .into_iter()
            .flatten()
            .all(|n| n <= 6)
    }
}

/// Document playback preferences in seconds. Turning transitions off preserves their length.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneAnimation {
    pub enabled: bool,
    pub transition: f64,
    pub pause: f64,
}

impl Default for SceneAnimation {
    fn default() -> Self {
        Self {
            enabled: true,
            transition: 2.,
            pause: 1.,
        }
    }
}
impl SceneAnimation {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn supported(&self) -> bool {
        (0.0..=60.0).contains(&self.transition) && (0.0..=60.0).contains(&self.pause)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneCamera {
    pub target: [f32; 3],
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_deg: f32,
    pub perspective: bool,
    #[serde(default)]
    pub two_point: bool,
    #[serde(default)]
    pub roll_deg: f32,
    pub frame_aspect: Option<f32>,
    #[serde(default)]
    pub shift_x: f32,
    #[serde(default)]
    pub shift_y: f32,
    #[serde(default)]
    pub pan_shift_x: f32,
    #[serde(default)]
    pub pan_shift_y: f32,
    pub clip_near: Option<f32>,
    pub clip_far: Option<f32>,
    pub sensor: Option<[f32; 2]>,
    pub composition_guide: Option<String>,
    #[serde(default)]
    pub composition_turn: u8,
}

/// Only supplied fields change. Model input units are controlled by DocumentUnits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DimensionStyleEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_unit: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_step_mm: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneEdit {
    DimensionStyle {
        changes: DimensionStyleEdit,
    },
    DocumentUnits {
        settings: DocumentUnits,
    },
    Animation {
        settings: SceneAnimation,
    },
    Watermarks {
        pane: usize,
        edit: crate::WatermarkEdit,
    },
    ApplyStyle {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        watermarks: Option<Box<crate::WatermarkBundle>>,
        change: Box<PaneStyleChange>,
        aids: ModelingAids,
    },
    ModelingAids {
        aids: ModelingAids,
    },
    Add {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<usize>,
        name: String,
        folder: Option<String>,
        camera: SceneCamera,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<SceneStyle>,
    },
    Update {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<usize>,
        id: String,
        camera: SceneCamera,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        style: Option<SceneStyle>,
    },
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pane: Option<usize>,
        id: String,
    },
    Rename {
        id: String,
        name: String,
    },
    Move {
        id: String,
        parent: Option<String>,
        before: Option<String>,
    },
    Remove {
        id: String,
    },
    AddFolder {
        name: String,
        parent: Option<String>,
    },
    RenameFolder {
        folder: String,
        name: String,
    },
    MoveFolder {
        folder: String,
        parent: Option<String>,
    },
    RemoveFolder {
        folder: String,
    },
}

#[derive(Clone, Copy, Debug, Default, JsonSchema, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceMode {
    #[default]
    Textures,
    Shaded,
    HiddenLine,
    Monochrome,
    Wireframe,
}

#[derive(Clone, Copy, Debug, Default, JsonSchema, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileCap {
    #[default]
    Butt,
    Round,
    Square,
    RoundExtended,
}

#[derive(Clone, Copy, Debug, Default, JsonSchema, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointType {
    #[default]
    Default,
    Round,
    Square,
    Triangle,
}

/// A workbench preset changes exactly one pane. Camera and layout stay with
/// the host. The document keeps this pair only in the matching history entry.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaneStyleChange {
    pub pane: usize,
    pub before: SceneStyle,
    pub after: SceneStyle,
}

/// Resource-free viewport settings. Full scenes and saved panes share this schema.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SceneStyle {
    #[serde(skip_serializing_if = "SceneFog::is_default")]
    pub fog: SceneFog,
    #[serde(skip_serializing_if = "SceneShadow::is_default")]
    pub shadow: SceneShadow,
    pub face_mode: FaceMode,
    pub edges: bool,
    pub profiles: bool,
    pub profile_width: u8,
    pub profile_cap: ProfileCap,
    pub depth_cue: bool,
    pub depth_cue_width: u8,
    pub extensions: bool,
    pub extension_length: i8,
    pub endpoints: bool,
    pub endpoint_length: u8,
    pub endpoint_type: EndpointType,
    pub endpoint_size: u8,
    pub edge_color: [f32; 3],
    pub front_color: [f32; 3],
    pub back_color: [f32; 3],
    pub back_color_auto: bool,
    pub ground_grid: bool,
    pub axes: bool,
    pub xray: bool,
    pub xray_opacity: u8,
    pub material_transparency: bool,
    pub background: [f32; 3],
    pub sky: bool,
    pub sky_color: [f32; 3],
    pub horizon_color: Option<[f32; 3]>,
    pub horizon_color_effective: [f32; 3],
    pub ground: bool,
    pub ground_color: [f32; 3],
}

impl SceneStyle {
    pub fn supported(&self) -> bool {
        self.shadow.supported()
            && (0.0..=40000.0).contains(&self.fog.distance)
            && (0.01..=40000.0).contains(&self.fog.thickness)
            && (1..=20).contains(&self.profile_width)
            && (1..=20).contains(&self.depth_cue_width)
            && (-50..=50).contains(&self.extension_length)
            && (1..=50).contains(&self.endpoint_length)
            && (1..=50).contains(&self.endpoint_size)
            && (20..=80).contains(&self.xray_opacity)
            && [
                self.fog.color,
                self.edge_color,
                self.front_color,
                self.back_color,
                self.background,
                self.sky_color,
                self.horizon_color_effective,
                self.ground_color,
            ]
            .into_iter()
            .chain(self.horizon_color)
            .flatten()
            .all(|v| (0.0..=1.0).contains(&v))
    }
}

impl Default for SceneStyle {
    fn default() -> Self {
        let background = [244.0 / 255.0, 244.0 / 255.0, 242.0 / 255.0];
        Self {
            fog: SceneFog::default(),
            shadow: SceneShadow::default(),
            face_mode: FaceMode::Textures,
            edges: true,
            profiles: true,
            profile_width: 1,
            profile_cap: ProfileCap::Butt,
            depth_cue: false,
            depth_cue_width: 4,
            extensions: false,
            extension_length: 3,
            endpoints: false,
            endpoint_length: 3,
            endpoint_type: EndpointType::Default,
            endpoint_size: 6,
            edge_color: [0.39, 0.37, 0.34],
            front_color: [0.94, 0.93, 0.90],
            back_color: [0.62, 0.70, 0.78],
            back_color_auto: true,
            ground_grid: true,
            axes: false,
            xray: false,
            xray_opacity: 60,
            material_transparency: true,
            background,
            sky: false,
            sky_color: [0.925, 0.935, 0.945],
            horizon_color: None,
            horizon_color_effective: background,
            ground: false,
            ground_color: [0.815, 0.820, 0.815],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SceneFog {
    pub enabled: bool,
    pub distance: f64,
    pub thickness: f64,
    pub color: [f32; 3],
    pub use_background: bool,
}

impl SceneFog {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for SceneFog {
    fn default() -> Self {
        Self {
            enabled: false,
            distance: 10.0,
            thickness: 10.0,
            color: [0.74, 0.76, 0.78],
            use_background: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SceneShadow {
    pub enabled: bool,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub darkness: f32,
    pub utc_offset: Option<i8>,
}

impl SceneShadow {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn days_in_month(month: u8, year: u16) -> u8 {
        match month {
            2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        }
    }

    /// Settings have no stored year. A leap-day view remains readable in any year.
    pub fn supported(&self) -> bool {
        (1..=Self::days_in_month(self.month, 2000)).contains(&self.day)
            && self.hour < 24
            && self.minute < 60
            && (0.0..=1.0).contains(&self.darkness)
            && self.utc_offset.is_none_or(|h| (-12..=14).contains(&h))
    }
}

impl Default for SceneShadow {
    fn default() -> Self {
        Self {
            enabled: false,
            month: 3,
            day: 21,
            hour: 12,
            minute: 0,
            darkness: 0.55,
            utc_offset: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ModelingAids {
    pub selected: [f32; 3],
    pub selected_explicit: bool,
    pub locked: [f32; 3],
    pub guides: [f32; 3],
    pub section_active: [f32; 3],
    pub section_inactive: [f32; 3],
    pub section_cut: [f32; 3],
    pub section_cut_width: f32,
    #[serde(skip_serializing_if = "ModelingAids::default_fill_color")]
    pub section_fill_color: [f32; 3],
    #[serde(skip_serializing_if = "ModelingAids::default_visible")]
    pub show_section_fill: bool,
    pub show_hidden_geometry: bool,
    pub show_guides: bool,
    pub show_axes: bool,
    pub show_section_planes: bool,
    pub show_section_cuts: bool,
    pub color_by_layer: bool,
    #[serde(skip_serializing_if = "ModelingAids::default_visible")]
    pub model_linetypes: bool,
}

impl Default for ModelingAids {
    fn default() -> Self {
        Self {
            selected: [0.95, 0.45, 0.16],
            selected_explicit: false,
            locked: [0.9, 0.12, 0.12],
            guides: [70.0 / 255.0, 90.0 / 255.0, 120.0 / 255.0],
            section_active: [243.0 / 255.0, 115.0 / 255.0, 41.0 / 255.0],
            section_inactive: [178.0 / 255.0, 182.0 / 255.0, 188.0 / 255.0],
            section_cut: [0.13, 0.17, 0.23],
            section_cut_width: 2.5,
            section_fill_color: [0.32, 0.34, 0.38],
            show_section_fill: true,
            show_hidden_geometry: false,
            show_guides: true,
            show_axes: false,
            show_section_planes: true,
            show_section_cuts: true,
            color_by_layer: false,
            model_linetypes: true,
        }
    }
}

impl ModelingAids {
    fn default_fill_color(value: &[f32; 3]) -> bool {
        *value == Self::default().section_fill_color
    }

    fn default_visible(value: &bool) -> bool {
        *value
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn supported(&self) -> bool {
        // Native axes belong to the pane style. The legacy host sends them here.
        !self.show_axes
            && (1.0..=20.0).contains(&self.section_cut_width)
            && [
                self.selected,
                self.locked,
                self.guides,
                self.section_active,
                self.section_inactive,
                self.section_cut,
                self.section_fill_color,
            ]
            .into_iter()
            .flatten()
            .all(|c| (0.0..=1.0).contains(&c))
    }
}
