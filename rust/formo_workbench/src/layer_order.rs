// SPDX-License-Identifier: GPL-3.0-or-later
//! Order panel rows independently of the document and reference indices.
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
    const FILE: &str = "standalone-layer-order-v1.json";

    impl LayerOrder {
        pub(in crate::app) fn load(&mut self) {
            if let Ok(dir) = project_store::data_folder()
                && let Ok(file) = std::fs::File::open(dir.join(FILE))
            {
                let mut bytes = Vec::new();
                if file.take(513).read_to_end(&mut bytes).is_ok()
                    && bytes.len() <= 512
                    && let Ok(order) = serde_json::from_slice(&bytes)
                {
                    self.apply(order);
                }
            }
        }
        fn save(&self) -> io::Result<()> {
            let dir = project_store::data_folder()?;
            std::fs::create_dir_all(&dir)?;
            api::write_model(&dir.join(FILE), &serde_json::to_vec(&self.order)?)
        }
    }

    impl Workbench {
        pub(in crate::app) fn layer_order_menu(&mut self, ui: &mut eframe::egui::Ui) {
            let button = self.icon_button(
                ui,
                "panel_options",
                self.t("Sort layers", "图层排序"),
                !self.busy,
            );
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|d| {
                d.insert_temp(eframe::egui::Id::new("qa-layer-sort"), button.rect.center())
            });
            let mut next = self.layer_order.order;
            chrome::menu(&button).show(|ui| {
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
            });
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
}
