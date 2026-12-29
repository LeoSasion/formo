// SPDX-License-Identifier: GPL-3.0-or-later
//! Read the sparse Qt scene fields only for a proven plain workbench file.
//! Names, occurrence IDs and folder links move into the editable native book.
//! The source display keeps the original doubles and optional lens fields.
use super::{Book, Folder, View};
use crate::model::{
    cuts::{self, Shape},
    fm_input::{unsupported, Lens},
    Result,
};
use formo_api::{ModelingAids, SceneAnimation, SceneCamera, SceneStyle};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Serialize)]
pub(in crate::model) struct Legacy {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_views: Option<Vec<Saved>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_style: Option<Style>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadows: Option<Shadows>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_folder_parents: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_animation: Option<Timing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_planes: Option<Vec<cuts::qt::Plane>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_boxes: Option<Vec<cuts::qt::BoxCut>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_view: Option<SectionView>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct SectionView {
    #[serde(skip_serializing_if = "Option::is_none")]
    planes_hidden: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cuts_hidden: Option<bool>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Timing {
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transition: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pause: Option<f64>,
}

#[derive(Deserialize, Serialize)]
pub(in crate::model) struct Saved {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden_layers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden_objects: Option<Vec<String>>,
    #[serde(flatten)]
    display: Display,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Display {
    target: [f64; 3],
    distance: f64,
    yaw: f64,
    pitch: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    fov: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parallel: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    two_point: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lens: Option<Lens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    section: Option<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    georef: Option<Georef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden_shown: Option<Hidden>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<Style>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shadows: Option<Shadows>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Section {
    // Qt always wrote active, including null. Only a cutting box was written.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    active: Option<u64>,
    planes_shown: bool,
    cuts_shown: bool,
    #[serde(rename = "box", skip_serializing_if = "Option::is_none")]
    active_box: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hidden {
    objects: bool,
    geometry: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Georef {
    map: bool,
    terrain: bool,
    survey: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Shadows {
    enabled: bool,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    darkness: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    utc_offset: Option<i8>,
}

type Color = [f64; 3];
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::model) struct Style {
    name: String,
    face_mode: formo_api::FaceMode,
    edges: bool,
    profiles: bool,
    back_edges: bool,
    edge_color: Color,
    front_color: Color,
    back_color: Option<Color>,
    background: Color,
    sky: bool,
    sky_color: Color,
    ground_color: Color,
    section_fill: bool,
    section_fill_color: Color,
    ambient_occlusion: bool,
    ao_distance: f64,
    ao_intensity: f64,
    fog_enabled: bool,
    fog_distance: f64,
    fog_thickness: f64,
    fog_color: Color,
    fog_use_background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_width: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    profile_cap: Option<formo_api::ProfileCap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth_cue: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth_cue_width: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extensions: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extension_length: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoints: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_length: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_type: Option<formo_api::EndpointType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_size: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    material_transparency: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    xray: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    xray_opacity: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ground: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ground_grid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    horizon_color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    show_guides: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color_by_layer: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model_linetypes: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    section_cut_width: Option<f64>,
}

fn color(c: Color) -> [f32; 3] {
    c.map(|v| v as f32)
}

impl Style {
    fn project(&self, aids: &mut ModelingAids) -> Result<SceneStyle> {
        let s = self;
        if s.back_edges
            || s.ambient_occlusion
            || s.ao_distance != 0.5
            || s.ao_intensity != 1.
            || s.name.len() > 256
            || [
                s.edge_color,
                s.front_color,
                s.background,
                s.sky_color,
                s.ground_color,
                s.fog_color,
                s.section_fill_color,
            ]
            .into_iter()
            .chain(s.horizon_color)
            .chain(s.back_color)
            .flatten()
            .any(|x| !(0. ..=1.).contains(&x))
        {
            return Err(unsupported());
        }
        aids.show_section_fill = s.section_fill;
        aids.section_fill_color = color(s.section_fill_color);
        aids.show_guides = s.show_guides.unwrap_or(true);
        aids.color_by_layer = s.color_by_layer.unwrap_or(false);
        aids.model_linetypes = s.model_linetypes.unwrap_or(true);
        if let Some(width) = s.section_cut_width {
            if !(1. ..=20.).contains(&width) {
                return Err(unsupported());
            }
            aids.section_cut_width = width as f32;
        }
        let defaults = SceneStyle::default();
        Ok(SceneStyle {
            face_mode: s.face_mode,
            edges: s.edges,
            profiles: s.profiles,
            edge_color: color(s.edge_color),
            front_color: color(s.front_color),
            back_color_auto: s.back_color.is_none(),
            back_color: s.back_color.map(color).unwrap_or(defaults.back_color),
            background: color(s.background),
            sky: s.sky,
            sky_color: color(s.sky_color),
            horizon_color: s.horizon_color.map(color),
            horizon_color_effective: color(s.horizon_color.unwrap_or(s.background)),
            ground: s.ground.unwrap_or(s.sky),
            ground_grid: s.ground_grid.unwrap_or(false),
            ground_color: color(s.ground_color),
            fog: formo_api::SceneFog {
                enabled: s.fog_enabled,
                distance: s.fog_distance,
                thickness: s.fog_thickness,
                color: color(s.fog_color),
                use_background: s.fog_use_background,
            },
            profile_width: s.profile_width.unwrap_or(defaults.profile_width),
            profile_cap: s.profile_cap.unwrap_or(defaults.profile_cap),
            depth_cue: s.depth_cue.unwrap_or(defaults.depth_cue),
            depth_cue_width: s.depth_cue_width.unwrap_or(defaults.depth_cue_width),
            extensions: s.extensions.unwrap_or(defaults.extensions),
            extension_length: s.extension_length.unwrap_or(defaults.extension_length),
            endpoints: s.endpoints.unwrap_or(defaults.endpoints),
            endpoint_length: s.endpoint_length.unwrap_or(defaults.endpoint_length),
            endpoint_type: s.endpoint_type.unwrap_or(defaults.endpoint_type),
            endpoint_size: s.endpoint_size.unwrap_or(defaults.endpoint_size),
            material_transparency: s
                .material_transparency
                .unwrap_or(defaults.material_transparency),
            xray: s.xray.unwrap_or(defaults.xray),
            xray_opacity: s.xray_opacity.unwrap_or(defaults.xray_opacity),
            ..defaults
        })
    }
}

impl Shadows {
    fn project(&self) -> Result<formo_api::SceneShadow> {
        let s = self;
        if !(0. ..=1.).contains(&s.darkness) {
            return Err(unsupported());
        }
        let shadow = formo_api::SceneShadow {
            enabled: s.enabled,
            month: s.month,
            day: s.day,
            hour: s.hour,
            minute: s.minute,
            darkness: s.darkness as f32,
            utc_offset: s.utc_offset,
        };
        if !shadow.supported() {
            return Err(unsupported());
        }
        Ok(shadow)
    }
}

// The original project look supplies the initial pane when Qt saved no
// pane layout. A subsequently saved native pane always takes precedence.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Base {
    style: Style,
    #[serde(skip_serializing_if = "Option::is_none")]
    shadows: Option<Shadows>,
}
impl Base {
    pub(super) fn project(&self, aids: &mut ModelingAids) -> Result<SceneStyle> {
        let mut style = self.style.project(aids)?;
        if let Some(s) = &self.shadows {
            style.shadow = s.project()?;
        }
        if !style.supported() || !aids.supported() {
            return Err(unsupported());
        }
        Ok(style)
    }
}

impl Display {
    fn project(&self) -> Result<(SceneCamera, Option<SceneStyle>, ModelingAids)> {
        let default = Lens::default();
        let lens = self.lens.as_ref().unwrap_or(&default);
        if self
            .georef
            .as_ref()
            .is_some_and(|g| g.map || g.terrain || g.survey)
            || self.hidden_shown.as_ref().is_some_and(|h| h.objects)
            || self.fov.is_some_and(|f| !(0. < f && f < 180.))
            || [
                lens.shift_x,
                lens.shift_y,
                lens.pan_shift_x,
                lens.pan_shift_y,
            ]
            .into_iter()
            .flatten()
            .any(|v| v.abs() > 1.)
            || lens.roll_deg.is_some_and(|v| v.abs() > 360.)
            || lens.clip_near.is_some_and(|v| !(0.001..=1e6).contains(&v))
            || lens.clip_far.is_some_and(|v| !(0.01..=1e6).contains(&v))
            || lens
                .frame_aspect
                .is_some_and(|v| !(0.001..=1000.).contains(&v))
            || lens
                .sensor
                .is_some_and(|s| s.iter().any(|v| !(1. ..=100.).contains(v)))
            || lens.composition_turn.is_some_and(|v| v > 7)
        {
            return Err(unsupported());
        }
        let camera = SceneCamera {
            target: self.target.map(|x| x as f32),
            distance: self.distance as f32,
            yaw: self.yaw as f32,
            pitch: self.pitch as f32,
            fov_deg: self.fov.unwrap_or(45.) as f32,
            perspective: !self.parallel.unwrap_or(false),
            two_point: self.two_point.unwrap_or(false),
            roll_deg: lens.roll_deg.unwrap_or_default() as f32,
            frame_aspect: lens.frame_aspect.map(|v| v as f32),
            shift_x: lens.shift_x.unwrap_or_default() as f32,
            shift_y: lens.shift_y.unwrap_or_default() as f32,
            pan_shift_x: lens.pan_shift_x.unwrap_or_default() as f32,
            pan_shift_y: lens.pan_shift_y.unwrap_or_default() as f32,
            clip_near: lens.clip_near.map(|v| v as f32),
            clip_far: lens.clip_far.map(|v| v as f32),
            sensor: lens.sensor.map(|s| s.map(|x| x as f32)),
            composition_guide: lens.composition_guide.clone(),
            composition_turn: lens.composition_turn.unwrap_or_default(),
        };
        let mut aids = ModelingAids::default();
        if let Some(hidden) = &self.hidden_shown {
            aids.show_hidden_geometry = hidden.geometry;
        }
        if let Some(section) = &self.section {
            aids.show_section_planes = section.planes_shown;
            aids.show_section_cuts = section.cuts_shown;
        }
        let mut style = self
            .style
            .as_ref()
            .map(|s| s.project(&mut aids))
            .transpose()?;
        if let Some(s) = &self.shadows {
            let shadow = s.project()?;
            if let Some(style) = &mut style {
                style.shadow = shadow;
            } else if !shadow.is_default() {
                return Err(unsupported());
            }
        }
        Ok((camera, style, aids))
    }

    pub(super) fn matches(&self, v: &View) -> bool {
        v.cuts.is_empty()
            && v.watermarks.is_default()
            && self.project().is_ok_and(|(camera, style, aids)| {
                camera == v.camera && style == v.style && aids == v.aids
            })
    }

    pub(super) fn recalls_sections(&self) -> bool {
        self.section.is_some()
    }

    pub(super) fn cut_refs(&self) -> [Option<u64>; 2] {
        self.section
            .as_ref()
            .map_or([None; 2], |s| [s.active, s.active_box])
    }

    // Match stable UIDs, never row positions. Both kinds share one namespace.
    pub(super) fn resolve_cuts(&self, rows: &[cuts::Section]) -> Result<[Option<u64>; 2]> {
        let refs = self.cut_refs();
        for (kind, id) in refs.into_iter().enumerate() {
            let Some(id) = id else { continue };
            let mut found = rows.iter().filter(|s| s.id == id);
            let row = found.next().ok_or_else(unsupported)?;
            if found.next().is_some() || matches!(row.shape, Shape::Box { .. }) != (kind == 1) {
                return Err(unsupported());
            }
        }
        Ok(refs)
    }

    pub(super) fn without_cut(&self, id: u64) -> Option<Self> {
        if !self.cut_refs().contains(&Some(id)) {
            return None;
        }
        let mut next = self.clone();
        let section = next.section.as_mut()?;
        section.active = section.active.filter(|&uid| uid != id);
        section.active_box = section.active_box.filter(|&uid| uid != id);
        Some(next)
    }
}

impl Legacy {
    pub(in crate::model) fn present(&self) -> bool {
        self.saved_views.is_some()
            || self.scene_folders.is_some()
            || self.scene_folder_parents.is_some()
            || self.scene_animation.is_some()
            || self.section_planes.is_some()
            || self.section_boxes.is_some()
            || self.section_view.is_some()
    }

    pub(in crate::model) fn convert(self, namespace: &str, has_sections: bool) -> Result<Book> {
        // Document must have moved both tables into its live sections first.
        if self.section_planes.is_some() || self.section_boxes.is_some() {
            return Err(unsupported());
        }
        let mut book = Book::default();
        if let Some(style) = self.display_style {
            let base = Base {
                style,
                shadows: self.shadows,
            };
            base.project(&mut book.aids)?;
            book.qt_base = Some(Arc::new(base));
        } else if self.shadows.is_some() {
            return Err(unsupported());
        } else if has_sections {
            // Qt Style() supplies this inherited color when no style was saved.
            book.aids.section_fill_color = [0.35, 0.37, 0.41];
        }
        if let Some(view) = self.section_view {
            book.aids.show_section_planes = !view.planes_hidden.unwrap_or(false);
            book.aids.show_section_cuts = !view.cuts_hidden.unwrap_or(false);
        }
        if let Some(t) = self.scene_animation {
            let defaults = SceneAnimation::default();
            book.animation = SceneAnimation {
                enabled: t.enabled.unwrap_or(defaults.enabled),
                transition: t.transition.unwrap_or(defaults.transition),
                pause: t.pause.unwrap_or(defaults.pause),
            };
        }
        let mut parents = self.scene_folder_parents.unwrap_or_default();
        let folders = self.scene_folders.unwrap_or_default();
        let views = self.saved_views.unwrap_or_default();
        if folders.len() > 128 || views.len() > 256 {
            return Err(unsupported());
        }
        for name in folders {
            book.folders.push(Folder {
                parent: parents.remove(&name),
                name,
            });
        }
        if !parents.is_empty() {
            return Err(unsupported());
        }
        let ns = uuid::Uuid::parse_str(namespace).map_err(|_| unsupported())?;
        for saved in views {
            let (camera, style, aids) = saved.display.project()?;
            let mut hidden_layers = saved.hidden_layers.unwrap_or_default();
            hidden_layers.sort_unstable();
            let mut hidden_objects = saved.hidden_objects;
            if let Some(ids) = &mut hidden_objects {
                ids.sort_unstable();
            }
            // Qt has no scene IDs. The same source must keep its identity on
            // reopen, and renaming it after conversion keeps the assigned ID.
            let id = uuid::Uuid::new_v5(&ns, format!("qt-scene:{}", saved.name).as_bytes())
                .simple()
                .to_string();
            book.views.push(Arc::new(View {
                id,
                name: saved.name,
                folder: saved.folder,
                hidden_layers: hidden_layers.into(),
                hidden_objects: hidden_objects.map(Into::into),
                cuts: vec![],
                watermarks: Default::default(),
                camera,
                style,
                aids,
                qt_display: Some(Arc::new(saved.display)),
            }));
        }
        Ok(book)
    }
}
