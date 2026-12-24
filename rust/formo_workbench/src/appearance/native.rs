// SPDX-License-Identifier: GPL-3.0-or-later
//! Portable styles in the local workbench. The model stores values, never
//! a dependency on another computer's preset names or preferences.
use super::{Catalog, FaceMode, ModelingAids, Preset, Style, StylePage, Workbench};
use crate::api::{self, FileStamp};
use formo_api::{Action, PaneStyleChange, Request, SceneEdit, Step};
use formo_api::{WatermarkBundle, WatermarkImages, WatermarkStack};
use formo_core::model::watermarks::{validate_images, validate_stack};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read},
    path::Path,
};

const LIMIT: u64 = 36 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    version: u8,
    styles: Vec<Saved>,
    #[serde(default, skip_serializing_if = "WatermarkImages::is_empty")]
    images: WatermarkImages,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    name: String,
    style: Style,
    aids: ModelingAids,
    #[serde(default, skip_serializing_if = "WatermarkStack::is_default")]
    watermarks: WatermarkStack,
}

impl Library {
    fn version(&self) -> u8 {
        if self.styles.iter().any(|s| !s.watermarks.is_default()) {
            2
        } else {
            1
        }
    }

    fn referenced_images(&self) -> HashSet<String> {
        self.styles
            .iter()
            .flat_map(|p| &p.watermarks.marks)
            .map(|m| m.image_key.clone())
            .collect()
    }
}

fn builtins() -> Vec<Preset> {
    use FaceMode::*;
    // Explicit Default in core/style.py differs from an unstyled project.
    [
        ("Default", Textures, false, false),
        ("Architectural", Textures, true, false),
        ("Shaded", Shaded, false, false),
        ("Hidden line", HiddenLine, true, false),
        ("Monochrome", Monochrome, true, false),
        ("Wireframe", Wireframe, true, false),
        ("X-ray", Textures, false, true),
    ]
    .into_iter()
    .map(|(name, face_mode, white, xray)| {
        let background = if white { [1.; 3] } else { [0.90, 0.91, 0.92] };
        Preset {
            name: name.into(),
            collection: "builtin".into(),
            style: Style {
                face_mode,
                xray,
                background,
                sky: !white,
                ground: !white,
                ground_grid: false,
                horizon_color_effective: background,
                edge_color: [0.13, 0.17, 0.23],
                front_color: [1.; 3],
                ..Default::default()
            },
            aids: Default::default(),
            watermarks: Vec::new(),
            watermarks_visible: true,
        }
    })
    .collect()
}

impl Preset {
    fn matches_marks(&self, bundle: &WatermarkBundle) -> bool {
        self.watermarks_visible == bundle.stack.visible
            && self
                .watermarks
                .iter()
                .map(|m| &m.data)
                .eq(&bundle.stack.marks)
    }

    fn bundle(&self) -> WatermarkBundle {
        WatermarkBundle {
            stack: WatermarkStack {
                visible: self.watermarks_visible,
                marks: self.watermarks.iter().map(|m| m.data.clone()).collect(),
            }
            .into(),
            images: self
                .watermarks
                .iter()
                .filter_map(|m| Some((m.image_key.clone(), m.png.clone()?)))
                .collect(),
        }
    }

    fn values(&self, current: Style, aids: ModelingAids) -> (Style, ModelingAids) {
        // Shadows follow the site and time. Built-ins do not specify axes,
        // hidden edge visibility or the document's section controls.
        let mut style = self.style;
        style.shadow = current.shadow;
        let mut settings = self.aids;
        if self.collection == "builtin" {
            style.axes = current.axes;
            settings.show_hidden_geometry = aids.show_hidden_geometry;
            settings.show_section_planes = aids.show_section_planes;
            settings.show_section_cuts = aids.show_section_cuts;
            settings.show_section_fill = aids.show_section_fill;
            settings.section_fill_color = aids.section_fill_color;
        }
        (style, settings)
    }

    fn mix(
        &self,
        current: Style,
        aids: ModelingAids,
        category: &str,
    ) -> Option<(Style, ModelingAids)> {
        let (s, settings) = self.values(current, aids);
        // Keep the same field ownership as core/style_mix.py, including
        // automatic back colors, the horizon cache and background fog.
        let mut out = current;
        match category {
            "edges" => {
                out.edges = s.edges;
                out.profiles = s.profiles;
                out.profile_width = s.profile_width;
                out.profile_cap = s.profile_cap;
                out.depth_cue = s.depth_cue;
                out.depth_cue_width = s.depth_cue_width;
                out.extensions = s.extensions;
                out.extension_length = s.extension_length;
                out.endpoints = s.endpoints;
                out.endpoint_length = s.endpoint_length;
                out.endpoint_type = s.endpoint_type;
                out.endpoint_size = s.endpoint_size;
                out.edge_color = s.edge_color;
            }
            "faces" => {
                out.face_mode = s.face_mode;
                out.front_color = s.front_color;
                out.back_color = s.back_color;
                out.back_color_auto = s.back_color_auto;
                out.material_transparency = s.material_transparency;
                out.xray = s.xray;
                out.xray_opacity = s.xray_opacity;
            }
            "background" => {
                out.background = s.background;
                out.sky = s.sky;
                out.sky_color = s.sky_color;
                out.ground = s.ground;
                out.ground_color = s.ground_color;
                out.ground_grid = s.ground_grid;
                out.horizon_color = s.horizon_color;
                out.horizon_color_effective = s.horizon_color_effective;
                out.fog = s.fog;
            }
            "watermarks" => {}
            "modeling" => {
                out.axes = s.axes;
                return Some((out, settings));
            }
            _ => return None,
        }
        Some((out, aids))
    }
}

fn read_library(path: &Path) -> io::Result<(Library, Option<FileStamp>)> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok((
                Library {
                    version: 1,
                    styles: vec![],
                    images: Default::default(),
                },
                None,
            ));
        }
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let library: Library = serde_json::from_slice(&bytes)?;
    let mut names: HashSet<_> = builtins().into_iter().map(|p| p.name).collect();
    if library.version != library.version()
        || validate_images(&library.images).is_err()
        || library.referenced_images().len() != library.images.len()
        || !library.styles.iter().all(|p| {
            valid_name(&p.name)
                && names.insert(p.name.clone())
                && p.style.supported()
                && p.aids.supported()
                && validate_stack(&p.watermarks, &library.images).is_ok()
        })
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((library, Some(FileStamp::of(&bytes))))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 120
        && !name.chars().any(char::is_control)
}

fn catalog((library, stamp): (Library, Option<FileStamp>)) -> Catalog {
    let mut styles = builtins();
    styles.extend(library.styles.into_iter().map(|p| {
        Preset {
            name: p.name,
            collection: "user".into(),
            style: p.style,
            aids: p.aids,
            watermarks_visible: p.watermarks.visible,
            watermarks: p
                .watermarks
                .marks
                .into_iter()
                .map(|m| super::watermarks::Watermark {
                    png: Some(library.images[&m.image_key].clone()),
                    data: m,
                })
                .collect(),
        }
    }));
    Catalog { styles, stamp }
}

impl Workbench {
    pub(super) fn load_native_catalog(&mut self) {
        let loaded = self
            .projects
            .style_library_path()
            .and_then(|p| read_library(&p).ok());
        self.appearance.catalog_error = loaded.is_none().then(|| {
            self.t(
                "Could not read My styles. Check the local library and reload.",
                "无法读取“我的样式”，请检查本地样式库并重新载入。",
            )
            .to_owned()
        });
        self.appearance.catalog = Some(loaded.map(catalog).unwrap_or_else(|| Catalog {
            styles: builtins(),
            stamp: None,
        }));
    }

    pub(super) fn native_style_name(&self) -> Option<String> {
        let current = self.native_style();
        let aids = self.viewport.modeling_aids();
        self.appearance
            .catalog
            .iter()
            .flat_map(|c| c.styles.iter())
            .rev()
            .find(|p| {
                p.values(current, aids) == (current, aids) && p.matches_marks(self.native_marks())
            })
            .map(|p| p.name.clone())
    }

    pub(in crate::app) fn native_style_request(
        &mut self,
        command: &Value,
    ) -> Result<Option<Request>, String> {
        if self.appearance.catalog.is_none() {
            self.load_native_catalog();
        }
        let invalid = || {
            self.t(
                "Choose a valid style and category.",
                "请选择有效的样式和类别。",
            )
            .to_owned()
        };
        let preset = self
            .appearance
            .catalog
            .iter()
            .flat_map(|c| &c.styles)
            .find(|p| {
                command["name"] == p.name
                    && command.get("collection").is_none_or(|c| c == &p.collection)
            })
            .ok_or_else(invalid)?;
        let before = self.native_style();
        let old = self.viewport.modeling_aids();
        let (after, aids) = if command["op"] == "style_mix" {
            preset
                .mix(
                    before,
                    old,
                    command["category"].as_str().ok_or_else(invalid)?,
                )
                .ok_or_else(invalid)?
        } else {
            preset.values(before, old)
        };
        let watermarks = ((command["op"] == "style_apply" || command["category"] == "watermarks")
            && !preset.matches_marks(self.native_marks()))
        .then(|| Box::new(preset.bundle()));
        if (before, old) == (after, aids) && watermarks.is_none() {
            return Ok(None);
        }
        let change = Box::new(PaneStyleChange {
            pane: self.viewport.slot(),
            before,
            after,
        });
        let mut request = Request::new(Action::Apply);
        request.steps.push(Step::EditScene {
            edit: SceneEdit::ApplyStyle {
                change,
                aids,
                watermarks,
            },
        });
        Ok(Some(request))
    }

    // Called only from the Save or the named Delete confirmation dialog.
    pub(super) fn edit_native_library(&mut self, command: &Value) -> Result<(), String> {
        let failure = || {
            self.t(
                "Cannot update My styles. Check the library and reload.",
                "无法更新“我的样式”，请检查样式库并重新载入。",
            )
            .to_owned()
        };
        let path = self.projects.style_library_path().ok_or_else(failure)?;
        let name = command["name"]
            .as_str()
            .filter(|n| valid_name(n))
            .ok_or_else(failure)?;
        let (mut saved, stamp) = read_library(&path).map_err(|_| failure())?;
        let known = self.appearance.catalog.as_ref().ok_or_else(failure)?;
        if known.stamp != stamp {
            return Err(self
                .t(
                    "My styles changed on disk. Cancel and reload before trying again.",
                    "样式库已在磁盘上更改，请取消并重新载入后重试。",
                )
                .to_owned());
        }
        match command["op"].as_str() {
            Some("style_save") if !known.styles.iter().any(|p| p.name == name) => {
                for (key, png) in &self.native_marks().images {
                    if saved
                        .images
                        .insert(key.clone(), png.clone())
                        .is_some_and(|old| old != *png)
                    {
                        return Err(failure());
                    }
                }
                saved.styles.push(Saved {
                    watermarks: (*self.native_marks().stack).clone(),
                    name: name.into(),
                    style: Style {
                        shadow: Default::default(),
                        ..self.native_style()
                    },
                    aids: self.viewport.modeling_aids(),
                });
            }
            Some("style_delete") if command["collection"] == "user" => {
                let i = saved
                    .styles
                    .iter()
                    .position(|p| p.name == name)
                    .ok_or_else(failure)?;
                saved.styles.remove(i);
                let keep = saved.referenced_images();
                saved.images.retain(|key, _| keep.contains(key));
            }
            _ => return Err(failure()),
        }
        saved.version = saved.version();
        validate_images(&saved.images).map_err(|_| failure())?;
        let bytes = serde_json::to_vec(&saved).map_err(|_| failure())?;
        if bytes.len() as u64 > LIMIT {
            return Err(failure());
        }
        api::write_settings_if_current(&path, &bytes, stamp).map_err(|_| failure())?;
        self.appearance.catalog = Some(catalog((saved, Some(FileStamp::of(&bytes)))));
        self.appearance.catalog_error = None;
        self.appearance.my_styles = true;
        self.appearance.page = StylePage::Browse;
        self.appearance.prompt = None;
        Ok(())
    }
}
