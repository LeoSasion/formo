// SPDX-License-Identifier: GPL-3.0-or-later
//! Transient structure-panel queries. Filtering never changes model visibility.
use super::Workbench;
use crate::chrome;
#[cfg(any(test, feature = "qa-benchmark"))]
use eframe::egui;
use eframe::egui::Ui;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    All,
    Visible,
    Hidden,
    Locked,
    Selected,
    Components,
    Sections,
}

impl Kind {
    fn label(self, app: &Workbench) -> &'static str {
        match self {
            Self::All => app.t("All", "全部"),
            Self::Visible => app.t("Visible", "可见"),
            Self::Hidden => app.t("Hidden", "隐藏"),
            Self::Locked => app.t("Locked", "锁定"),
            Self::Selected => app.t("Selected", "已选"),
            Self::Components => app.t("Components", "组件"),
            Self::Sections => app.t("Sections", "剖面"),
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Filter {
    pub(super) kind: Kind,
    pub(super) invert: bool,
}

impl Filter {
    pub(super) fn active(self, query: &str) -> bool {
        !query.is_empty() || self != Self::default()
    }

    pub(super) fn section(
        self,
        query: &str,
        name: &str,
        symbol: &str,
        frame: bool,
        selected: bool,
    ) -> bool {
        let state = match self.kind {
            Kind::All | Kind::Sections => true,
            Kind::Visible => frame,
            Kind::Hidden => !frame,
            Kind::Selected => selected,
            _ => false,
        };
        (state
            && (matches_text(name, query) || (!symbol.is_empty() && matches_text(symbol, query))))
            != self.invert
    }
}

#[derive(Default)]
pub(super) struct Matches {
    pub(super) hits: HashSet<String>,
    pub(super) parents: HashSet<String>,
}

impl Workbench {
    pub(super) fn matching_groups(&self, query: &str) -> Matches {
        let filter = self.outliner_filter;
        let mut result = Matches::default();
        let mut states = HashMap::new();
        let mut selected = HashSet::new();
        if filter.kind == Kind::Selected {
            selected.extend(self.selected.iter().chain(&self.hidden_selection));
        }
        // The drawing emits parents before children. Inherit the eye and
        // padlock, independently of layer visibility and edit permission.
        for g in &self.outliner_groups {
            let (hide, lock) = g
                .parent
                .as_ref()
                .and_then(|p| states.get(p))
                .copied()
                .unwrap_or_default();
            let hidden = hide || g.hidden;
            let locked = lock || g.locked;
            states.insert(&g.id, (hidden, locked));
            let state = match filter.kind {
                Kind::All => true,
                Kind::Visible => !hidden,
                Kind::Hidden => hidden,
                Kind::Locked => locked,
                Kind::Selected => selected.contains(&g.id),
                Kind::Components => g.component,
                Kind::Sections => false,
            };
            let (en, zh) = if g.billboard {
                ("image", "图片")
            } else if g.component {
                ("component", "组件")
            } else if g.solid_text {
                ("3d text", "立体文字")
            } else {
                ("group", "组")
            };
            let hit = state
                && [g.name.as_str(), &g.layer, en, zh]
                    .iter()
                    .any(|v| matches_text(v, query));
            if hit != filter.invert {
                result.hits.insert(g.id.clone());
            }
        }
        // Keep the route to a match without including the ancestor in
        // Shift ranges unless it is a match in its own right.
        for g in self.outliner_groups.iter().rev() {
            if let Some(parent) = &g.parent
                && (result.hits.contains(&g.id) || result.parents.contains(&g.id))
            {
                result.parents.insert(parent.clone());
            }
        }
        result
    }

    pub(super) fn outliner_filter_menu(&mut self, ui: &mut Ui, width: f32) {
        let mut filter = self.outliner_filter;
        let mut label = filter.kind.label(self).to_owned();
        if filter.invert {
            label.insert_str(0, "≠ ");
        }
        let button = chrome::combo_box("outliner-filter")
            .width(width)
            .height(chrome::menu_list_height(340.))
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.set_min_width(158.);
                for kind in [
                    Kind::All,
                    Kind::Visible,
                    Kind::Hidden,
                    Kind::Locked,
                    Kind::Selected,
                    Kind::Components,
                    Kind::Sections,
                ] {
                    let option = chrome::combo_option(ui, &mut filter.kind, kind, kind.label(self));
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new(format!("qa-tree-filter-{kind:?}")),
                            option.rect.center(),
                        )
                    });
                    if option.clicked() {
                        ui.close();
                    }
                }
                ui.separator();
                let invert = chrome::menu_row(
                    ui,
                    self.t("Invert filter", "反向筛选"),
                    "",
                    filter.invert,
                    true,
                );
                #[cfg(any(test, feature = "qa-benchmark"))]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-tree-invert"), invert.rect.center())
                });
                if invert.clicked() {
                    filter.invert = !filter.invert;
                    ui.close();
                }
            })
            .response;
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-tree-filter"), button.rect.center()));
        button.on_hover_text(self.t(
            "Filter the tree without changing visibility",
            "筛选模型结构，不改变模型可见性",
        ));
        self.outliner_filter = filter;
    }
}

// Plain text matches anywhere. With wildcards the pattern covers the
// entire field. Restart only at the last star and advance one Unicode
// scalar each time, without recursion or building a pattern automaton.
pub(super) fn matches_text(value: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let lower = value.to_lowercase();
    if !query.contains(['*', '?']) {
        return lower.contains(query);
    }
    let mut text = lower.as_str();
    let mut pattern = query;
    let mut restart = None;
    while let Some(c) = text.chars().next() {
        if let Some(tail) = pattern.strip_prefix('*') {
            pattern = tail;
            restart = Some((text, tail));
        } else if let Some(tail) = pattern
            .strip_prefix('?')
            .or_else(|| pattern.strip_prefix(c))
        {
            text = &text[c.len_utf8()..];
            pattern = tail;
        } else if let Some((candidate, tail)) = restart
            && let Some(next) = candidate.chars().next()
        {
            text = &candidate[next.len_utf8()..];
            pattern = tail;
            restart = Some((text, tail));
        } else {
            return false;
        }
    }
    pattern.trim_matches('*').is_empty()
}
