// SPDX-License-Identifier: GPL-3.0-or-later
//! Sort sibling rows only. The document, pick order and instance paths stay untouched.
use super::{Workbench, layer_order, outliner_filter::Matches};
use crate::{api::OutlinerGroup, chrome};
use eframe::egui;
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Document,
    Name,
    Layer,
}

#[derive(Default)]
pub(super) struct TreeOrder {
    pub(super) mode: Mode,
    index: Vec<usize>,
    by_layer: layer_order::Order,
    pub(super) folded: HashSet<String>,
    pub(super) branches: HashSet<String>,
    pub(super) heading_click: Option<egui::Id>,
    pub(super) collapsed: HashSet<String>,
}

pub(super) struct Heading {
    pub(super) name: String,
    pub(super) count: usize,
    pub(super) folded: bool,
}

impl TreeOrder {
    pub(super) fn sync_branches(&mut self, groups: &[OutlinerGroup]) {
        self.branches.clear();
        for g in groups {
            if let Some(parent) = &g.parent
                && !self.branches.contains(parent)
            {
                self.branches.insert(parent.clone());
            }
        }
        self.collapsed.retain(|id| self.branches.contains(id));
        if !self.folded.is_empty() {
            let layers: HashSet<_> = groups
                .iter()
                .filter(|g| g.parent.is_none())
                .map(|g| &g.layer)
                .collect();
            self.folded.retain(|layer| layers.contains(layer));
        }
    }

    pub(super) fn reveal_scope(
        &mut self,
        groups: &[OutlinerGroup],
        objects: &[crate::api::Object],
    ) {
        if self.collapsed.is_empty() && self.folded.is_empty() {
            return;
        }
        // Every editable sibling shares a parent. Follow its original path
        // backwards, even when names repeat in unrelated branches.
        let Some(member) = objects.iter().find(|o| o.kind == "group") else {
            return;
        };
        let mut target = &member.id;
        for group in groups.iter().rev() {
            if group.id != *target {
                continue;
            }
            if group.id != member.id {
                self.collapsed.remove(&group.id);
            }
            if let Some(parent) = &group.parent {
                target = parent;
            } else {
                self.folded.remove(&group.layer);
                break;
            }
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.index.clear();
    }

    pub(super) fn apply(&mut self, mode: Mode) {
        if mode != self.mode {
            self.mode = mode;
            self.invalidate();
        }
    }

    // Cached until a snapshot, a mode change or a new order in Layers.
    fn rebuild(
        &mut self,
        groups: &[OutlinerGroup],
        layers: &[crate::api::Layer],
        order: &mut layer_order::LayerOrder,
    ) {
        self.index.clear();
        self.by_layer = order.order;
        if self.mode == Mode::Document {
            self.index.extend(0..groups.len());
            return;
        }
        let mut children = HashMap::<_, Vec<usize>>::new();
        for (i, g) in groups.iter().enumerate() {
            children.entry(g.parent.as_deref()).or_default().push(i);
        }
        let mut rank = HashMap::new();
        if self.mode == Mode::Layer {
            for (position, &index) in order.indices(layers).iter().enumerate() {
                rank.insert(layers[index].name.as_str(), position);
            }
        }
        for siblings in children.values_mut().filter(|v| v.len() > 1) {
            if self.mode == Mode::Name {
                siblings.sort_by_cached_key(|&i| layer_order::natural(&groups[i].name));
            } else {
                siblings.sort_by_key(|&i| {
                    let layer = groups[i].layer.as_str();
                    (rank.get(layer).copied().unwrap_or(rank.len()), layer)
                });
            }
        }
        let mut pending = children.remove(&None).unwrap_or_default();
        pending.reverse();
        while let Some(i) = pending.pop() {
            self.index.push(i);
            if let Some(branch) = children.remove(&Some(groups[i].id.as_str())) {
                pending.extend(branch.into_iter().rev());
            }
        }
        if self.index.len() != groups.len() {
            // A missing parent in a partial snapshot must not hide any objects.
            self.index.clear();
            self.index.extend(0..groups.len());
        }
    }

    pub(super) fn prepare(
        &mut self,
        groups: &[OutlinerGroup],
        layers: &[crate::api::Layer],
        order: &mut layer_order::LayerOrder,
    ) {
        if self.index.len() != groups.len()
            || (self.mode == Mode::Layer && self.by_layer != order.order)
        {
            self.rebuild(groups, layers, order);
        }
    }

    pub(super) fn ordered<'a>(
        &'a self,
        groups: &'a [OutlinerGroup],
    ) -> impl Iterator<Item = &'a OutlinerGroup> {
        // Menu enablement only counts eligible rows and may run before layout.
        (0..groups.len()).map(move |i| &groups[self.index.get(i).copied().unwrap_or(i)])
    }

    pub(super) fn rows<'a>(
        &'a self,
        groups: &'a [OutlinerGroup],
        matches: Option<&'a Matches>,
        headings: &'a mut HashMap<String, Heading>,
    ) -> impl Iterator<Item = &'a OutlinerGroup> {
        let mut current: Option<(&str, &str)> = None;
        let mut folded = false;
        let mut collapsed_depth = None;
        self.ordered(groups).filter(move |&g| {
            if matches.is_none() && !self.collapsed.is_empty() {
                if collapsed_depth.is_some_and(|depth| g.depth > depth) {
                    return false;
                }
                collapsed_depth = self.collapsed.contains(&g.id).then_some(g.depth);
            }
            if matches.is_some_and(|m| !m.hits.contains(&g.id) && !m.parents.contains(&g.id)) {
                return false;
            }
            if self.mode == Mode::Layer && g.parent.is_none() {
                if let Some((layer, id)) = current
                    && layer == g.layer
                {
                    headings.get_mut(id).unwrap().count += 1;
                } else {
                    current = Some((&g.layer, &g.id));
                    // Search temporarily reveals the path to every hit.
                    folded = matches.is_none() && self.folded.contains(&g.layer);
                    headings.insert(
                        g.id.clone(),
                        Heading {
                            name: g.layer.clone(),
                            count: 1,
                            folded,
                        },
                    );
                    // Even a folded layer needs its heading row.
                    return true;
                }
            }
            !folded
        })
    }
}

impl Workbench {
    pub(super) fn outliner_order_menu(&mut self, ui: &mut egui::Ui, title: egui::Rect) {
        let button = self.row_icon(
            ui,
            egui::Rect::from_center_size(
                title.right_center() - egui::vec2(14., 0.),
                egui::Vec2::splat(28.),
            ),
            "panel_options",
            self.t("Outliner options", "模型结构选项"),
            true,
        );
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-tree-order"), button.rect.center()));
        let mut next = self.tree_order.mode;
        let root_state = ui.id().with("document_expanded");
        chrome::menu(&button).show(|ui| {
            ui.set_min_width(if self.chinese { 180. } else { 244. });
            for (mode, en, zh) in [
                (Mode::Document, "Model order", "模型顺序"),
                (Mode::Name, "By name", "按名称"),
                (Mode::Layer, "By layer", "按图层"),
            ] {
                let choice = chrome::combo_option(ui, &mut next, mode, self.t(en, zh));
                #[cfg(any(test, feature = "qa-benchmark"))]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(format!("qa-tree-order-{mode:?}")),
                        choice.rect.center(),
                    )
                });
                if choice.clicked() {
                    ui.close();
                }
            }
            if !self.tree_order.branches.is_empty()
                || (next == Mode::Layer && !self.outliner_groups.is_empty())
            {
                ui.separator();
                let expand = ui.data(|data| data.get_temp::<bool>(root_state)) == Some(false)
                    || !self.tree_order.collapsed.is_empty()
                    || (next == Mode::Layer && !self.tree_order.folded.is_empty());
                let label = if expand {
                    self.t("Expand all", "全部展开")
                } else {
                    self.t("Collapse all", "全部折叠")
                };
                let enabled = !self.outliner_filter.active(self.search.trim());
                let fold = chrome::menu_row(ui, label, "", false, enabled);
                #[cfg(any(test, feature = "qa-benchmark"))]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-tree-fold-all"), fold.rect.center())
                });
                if enabled && fold.clicked() {
                    if expand {
                        ui.data_mut(|data| data.insert_temp(root_state, true));
                        self.tree_order.collapsed.clear();
                        self.tree_order.folded.clear();
                    } else {
                        self.tree_order
                            .collapsed
                            .clone_from(&self.tree_order.branches);
                        if next == Mode::Layer {
                            self.tree_order.folded.extend(
                                self.outliner_groups
                                    .iter()
                                    .filter(|g| g.parent.is_none())
                                    .map(|g| g.layer.clone()),
                            );
                        }
                    }
                    ui.close();
                }
            }
            self.restore_objects_menu(ui);
            self.root_flags_menu(ui);
        });
        self.tree_order.apply(next);
    }
}
