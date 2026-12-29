// SPDX-License-Identifier: GPL-3.0-or-later
//! Local layer panel preferences, independent of document history.
use crate::api::Layer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Mode {
    #[default]
    Created,
    Name,
    Visible,
    Locked,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    pub(super) mode: Mode,
    pub(super) descending: bool,
}

#[derive(Default)]
pub(super) struct LayerOrder {
    pub(super) order: Order,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) hide_in_existing_scenes: bool,
    #[cfg(not(target_arch = "wasm32"))]
    defaults_stamp: Option<crate::api::FileStamp>,
    index: Vec<usize>,
}

#[derive(PartialOrd, Ord, PartialEq, Eq)]
pub(super) enum Part {
    Number(usize, Vec<u8>),
    Text(Vec<u8>),
}

pub(super) fn natural(name: &str) -> Vec<Part> {
    // The length of the significant digits orders numbers without overflow.
    name.to_lowercase()
        .as_bytes()
        .chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit())
        .map(|part| {
            if part[0].is_ascii_digit() {
                let first = part.iter().position(|&n| n != b'0').unwrap_or(part.len());
                let digits = &part[first..];
                Part::Number(digits.len(), digits.to_vec())
            } else {
                Part::Text(part.to_vec())
            }
        })
        .collect()
}

impl LayerOrder {
    pub(super) fn invalidate(&mut self) {
        self.index.clear();
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn apply(&mut self, order: Order) {
        self.order = order;
        self.invalidate();
    }

    pub(super) fn indices(&mut self, layers: &[Layer]) -> &[usize] {
        if self.index.len() != layers.len() {
            self.index = (0..layers.len()).collect();
            let Order { mode, descending } = self.order;
            if mode == Mode::Created {
                if descending {
                    self.index.reverse();
                }
            } else if descending {
                self.index
                    .sort_by_cached_key(|&i| std::cmp::Reverse(natural(&layers[i].name)));
            } else {
                self.index.sort_by_cached_key(|&i| natural(&layers[i].name));
            }
            // Stable grouping keeps the requested order inside each group.
            self.index.sort_by_key(|&i| {
                let l = &layers[i];
                let secondary = match mode {
                    Mode::Visible => !l.visible,
                    Mode::Locked => !l.locked,
                    _ => false,
                };
                (l.name != formo_api::DEFAULT_LAYER, secondary)
            });
        }
        &self.index
    }
}

#[test]
fn layer_order_handles_long_numbers_and_stable_ties() {
    let mut names = [
        "Level 99.51",
        "Level 99.3",
        "level 100",
        "Level 01",
        "Level 1",
        "Level 10000000000000000000000000000000000000000000000000",
        "Level 9999999999999999999999999999999999999999999999999",
    ];
    names.sort_by_cached_key(|name| natural(name));
    assert_eq!(
        names,
        [
            "Level 01",
            "Level 1",
            "Level 99.3",
            "Level 99.51",
            "level 100",
            "Level 9999999999999999999999999999999999999999999999999",
            "Level 10000000000000000000000000000000000000000000000000",
        ]
    );
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::*;
    use crate::app::{Workbench, project_store};
    use crate::{api, chrome};
    use std::io::{self, Read};
    use std::path::{Path, PathBuf};
    const FILE: &str = "standalone-layer-order-v1.json";
    // Keep the strict v1 order format readable by earlier workbenches.
    const DEFAULTS: &str = "standalone-layer-defaults-v1.json";

    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct LayerDefaults {
        hide_in_existing_scenes: bool,
    }

    fn settings_dir() -> io::Result<Option<PathBuf>> {
        if cfg!(test) {
            return Ok(None);
        }
        if cfg!(feature = "qa-benchmark") || std::env::var_os("FORMO_QA_BACKGROUND").is_some() {
            // Only the private profile validated by desktop_replay may persist
            // QA changes. Never fall back to the user's profile.
            let (Some(data), Some(capture)) = (
                std::env::var_os("FORMO_WORKBENCH_DATA_DIR"),
                std::env::var_os("FORMO_QA_SCREENSHOTS"),
            ) else {
                return Ok(None);
            };
            let root = std::env::current_dir()?.canonicalize()?;
            let dir = PathBuf::from(data).canonicalize()?;
            return Ok((PathBuf::from(capture).canonicalize()? == root
                && dir == root.join("testdata"))
                .then_some(dir));
        }
        project_store::data_folder().map(Some)
    }

    fn read_setting(path: PathBuf) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let file = std::fs::File::open(path).ok()?;
        file.take(513).read_to_end(&mut bytes).ok()?;
        (bytes.len() <= 512).then_some(bytes)
    }

    impl LayerOrder {
        pub(in crate::app) fn load(&mut self) {
            if let Ok(Some(dir)) = settings_dir() {
                self.load_at(&dir);
            }
        }

        fn load_at(&mut self, dir: &Path) {
            if let Some(bytes) = read_setting(dir.join(FILE))
                && let Ok(order) = serde_json::from_slice(&bytes)
            {
                self.apply(order);
            }
            self.hide_in_existing_scenes = false;
            self.defaults_stamp = None;
            if let Some(bytes) = read_setting(dir.join(DEFAULTS))
                && let Ok(value) = serde_json::from_slice::<LayerDefaults>(&bytes)
            {
                self.hide_in_existing_scenes = value.hide_in_existing_scenes;
                self.defaults_stamp = Some(api::FileStamp::of(&bytes));
            }
        }

        fn save(&self) -> io::Result<()> {
            let Some(dir) = settings_dir()? else {
                return Ok(());
            };
            std::fs::create_dir_all(&dir)?;
            api::write_model(&dir.join(FILE), &serde_json::to_vec(&self.order)?)
        }

        fn set_default(&mut self, dir: Option<&Path>, hide: bool) -> io::Result<()> {
            if let Some(dir) = dir {
                let bytes = serde_json::to_vec(&LayerDefaults {
                    hide_in_existing_scenes: hide,
                })?;
                std::fs::create_dir_all(dir)?;
                api::write_settings_if_current(&dir.join(DEFAULTS), &bytes, self.defaults_stamp)?;
                self.defaults_stamp = Some(api::FileStamp::of(&bytes));
            }
            self.hide_in_existing_scenes = hide;
            Ok(())
        }
    }

    impl Workbench {
        pub(in crate::app) fn layer_order_menu(&mut self, ui: &mut eframe::egui::Ui) {
            let button = self.icon_button(
                ui,
                "panel_options",
                self.t("Layer options", "图层选项"),
                !self.busy,
            );
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                for key in ["qa-layer-sort", "qa-layer-more"] {
                    d.insert_temp(eframe::egui::Id::new(key), button.rect.center());
                }
            });
            let mut next = self.layer_order.order;
            let mut hide = self.layer_order.hide_in_existing_scenes;
            let width = if self.chinese { 260. } else { 332. };
            chrome::menu(&button).width(width).show(|ui| {
                for (mode, en, zh) in [
                    (Mode::Created, "Creation order", "创建顺序"),
                    (Mode::Name, "Name", "按名称"),
                    (Mode::Visible, "Visible first", "可见优先"),
                    (Mode::Locked, "Locked first", "锁定优先"),
                ] {
                    let choice = chrome::combo_option(ui, &mut next.mode, mode, self.t(en, zh));
                    #[cfg(feature = "qa-benchmark")]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            eframe::egui::Id::new(format!("qa-sort-{en}")),
                            choice.rect.center(),
                        )
                    });
                    if choice.clicked() {
                        next.descending = false;
                        ui.close();
                    }
                }
                ui.separator();
                if ui
                    .checkbox(&mut next.descending, self.t("Descending", "降序"))
                    .changed()
                {
                    ui.close();
                }
                ui.separator();
                let toggle = ui.checkbox(
                    &mut hide,
                    self.t("Hide new layers in existing scenes", "在已有场景中隐藏新建图层"),
                );
                #[cfg(any(test, feature = "qa-benchmark"))]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        eframe::egui::Id::new("qa-layer-new-hidden"),
                        toggle.rect.center(),
                    )
                });
                if toggle.changed() {
                    ui.close();
                }
                toggle.on_hover_text(self.t(
                    "Layers created with New Layer stay visible in the model. Existing scenes hide them when recalled.",
                    "通过“新建图层”创建的图层在模型中保持可见，切换到原有场景时隐藏。",
                ));
                self.layer_template_menu(ui);
            });
            if hide != self.layer_order.hide_in_existing_scenes
                && let Err(error) = settings_dir()
                    .and_then(|dir| self.layer_order.set_default(dir.as_deref(), hide))
            {
                self.error = Some(format!(
                    "{} {error}",
                    self.t("Could not save the new layer setting.", "未能保存新建图层设置。")
                ));
            }
            if next != self.layer_order.order {
                self.layer_order.apply(next);
                if let Err(error) = self.layer_order.save() {
                    self.error = Some(format!(
                        "{} {error}",
                        self.t("Could not save layer order.", "未能保存图层排序。")
                    ));
                }
            }
        }
    }

    #[test]
    fn layer_new_hidden_setting_round_trips_without_changing_legacy_order() {
        assert!(settings_dir().unwrap().is_none());
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let legacy = br#"{"mode":"name","descending":true}"#;
        std::fs::write(dir.join(FILE), legacy).unwrap();
        let mut panel = LayerOrder::default();
        panel.load_at(dir);
        assert!(!panel.hide_in_existing_scenes);
        assert!(panel.order.mode == Mode::Name && panel.order.descending);
        panel.set_default(Some(dir), true).unwrap();
        let mut reopened = LayerOrder::default();
        reopened.load_at(dir);
        assert!(reopened.hide_in_existing_scenes);
        reopened.set_default(Some(dir), false).unwrap();
        panel.load_at(dir);
        assert!(!panel.hide_in_existing_scenes);
        assert_eq!(std::fs::read(dir.join(FILE)).unwrap(), legacy);
    }

    #[test]
    fn layer_new_hidden_setting_refuses_stale_or_unknown_preferences() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let mut panel = LayerOrder::default();
        panel.set_default(Some(dir), true).unwrap();
        let foreign = br#"{"hide_in_existing_scenes":true,"future":1}"#;
        std::fs::write(dir.join(DEFAULTS), foreign).unwrap();
        assert!(panel.set_default(Some(dir), false).is_err());
        assert!(panel.hide_in_existing_scenes);
        panel.load_at(dir);
        assert!(!panel.hide_in_existing_scenes);
        assert!(panel.set_default(Some(dir), true).is_err());
        assert_eq!(std::fs::read(dir.join(DEFAULTS)).unwrap(), foreign);
    }
}
