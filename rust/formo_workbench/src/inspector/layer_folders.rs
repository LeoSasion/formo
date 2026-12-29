// SPDX-License-Identifier: GPL-3.0-or-later
//! Layer folders organize existing layer rows. Model membership, the drawing
//! pencil and list selection remain independent, even for identical names.
use super::*;
use formo_api::{DEFAULT_LAYER, LayerFolder};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub(super) struct FolderRows {
    collapsed: BTreeSet<String>,
    pub(super) selected: BTreeSet<String>,
    pub(super) anchor: Option<String>,
    focus: Option<String>,
    editor: Option<FolderEditor>,
    created: Option<String>,
}

struct FolderEditor {
    session: Option<String>,
    revision: Option<String>,
    rename: Option<String>,
    parent: Option<String>,
    value: String,
    preedit: Option<String>,
    focus: bool,
}

impl FolderRows {
    pub(super) fn filtered(&mut self) -> Self {
        Self {
            collapsed: std::mem::take(&mut self.collapsed),
            ..Default::default()
        }
    }

    pub(super) fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.focus = None;
    }
}

#[derive(Clone, Copy, Default)]
struct Summary {
    count: usize,
    visible: usize,
    locked: usize,
    printable: usize,
    marked: bool,
}

impl Summary {
    fn add(&mut self, layer: &crate::api::Layer, marked: bool) {
        self.count += 1;
        self.visible += usize::from(layer.visible);
        self.locked += usize::from(layer.locked);
        self.printable += usize::from(layer.printable);
        self.marked |= marked;
    }

    fn merge(&mut self, other: Self) {
        self.count += other.count;
        self.visible += other.visible;
        self.locked += other.locked;
        self.printable += other.printable;
        self.marked |= other.marked;
    }
}

pub(in crate::app) struct TreeRow {
    pub(in crate::app) name: String,
    pub(in crate::app) layer: Option<usize>,
    depth: usize,
    summary: Summary,
}

impl TreeRow {
    pub(super) fn indent(&self, width: f32) -> f32 {
        (self.depth as f32 * 12.).min((width - 100.).max(0.))
    }
}

#[derive(Default)]
struct Children {
    folders: Vec<usize>,
    layers: Vec<usize>,
}

struct Tree<'a> {
    folders: &'a [LayerFolder],
    layers: &'a [crate::api::Layer],
    children: Vec<Children>,
    selection: &'a LayerRows,
    query: LayerQuery<'a>,
}

impl Tree<'_> {
    // Visit each row once, including folded and filtered descendants. The
    // Individual folder switches use the complete subtree. In a filtered
    // batch their icons and actions must both reflect only the shown layers.
    fn append(
        &self, at: usize, depth: usize, inherited: bool, rows: &mut Vec<TreeRow>,
    ) -> (Summary, Summary) {
        let mut total = Summary::default();
        let mut shown = Summary::default();
        for &index in &self.children[at].folders {
            let name = &self.folders[index].name;
            let include = inherited || self.query.matches_folder(name);
            let start = rows.len();
            rows.push(TreeRow {
                name: name.clone(),
                layer: None,
                depth,
                summary: Summary::default(),
            });
            let (stats, matching) = self.append(index, depth + 1, include, rows);
            total.merge(stats);
            shown.merge(matching);
            if !include && rows.len() == start + 1 {
                rows.pop();
            } else {
                rows[start].summary = if self.query.active() && self.selection.folder_batch(&rows[start]) {
                    matching
                } else {
                    stats
                };
                if !self.query.active() && self.selection.folders.collapsed.contains(name) {
                    rows.truncate(start + 1);
                }
            }
        }
        for &i in &self.children[at].layers {
            let layer = &self.layers[i];
            let marked = self.selection.marked.contains(&layer.name);
            total.add(layer, marked);
            if inherited || self.query.matches_layer(layer) {
                shown.add(layer, marked);
                rows.push(TreeRow {
                    layer: Some(i),
                    name: layer.name.clone(),
                    depth,
                    summary: Summary::default(),
                });
            }
        }
        (total, shown)
    }
}

impl LayerRows {
    fn folder_batch(&self, item: &TreeRow) -> bool {
        !self.folders.selected.is_empty()
            && self.names.len() + self.folders.selected.len() > 1
            && self.selected_row(item)
    }

    // Selection, use and lock state can change without editing the query.
    // A row that stops matching must not remain a batch or Shift target.
    fn retain_filtered_rows(&mut self, rows: &[TreeRow]) {
        if self.anchor.is_none() && self.folders.anchor.is_none()
            && self.names.is_empty() && self.folders.selected.is_empty()
            && self.assignment.is_none()
        {
            return;
        }
        let shown: std::collections::HashSet<_> = rows.iter()
            .map(|r| (r.layer.is_some(), r.name.as_str())).collect();
        let layer = |name: &String| shown.contains(&(true, name.as_str()));
        let folder = |name: &String| shown.contains(&(false, name.as_str()));
        let old_count = self.names.len() + self.folders.selected.len();
        self.names.retain(layer);
        self.folders.selected.retain(folder);
        self.anchor = self.anchor.take().filter(layer);
        self.folders.anchor = self.folders.anchor.take().filter(folder);
        self.assignment = self.assignment.take().filter(|(name, _)| layer(name));
        if old_count != self.names.len() + self.folders.selected.len() {
            self.focus = self.focus.take().filter(layer).or_else(|| self.names.first().cloned());
            self.folders.focus = self.folders.focus.take().filter(folder);
            if self.focus.is_none() && self.folders.focus.is_none() {
                self.folders.focus = self.folders.selected.first().cloned();
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.keyboard_row = None;
                self.rename_click = None;
            }
        }
        if self.anchor.is_none() && self.folders.anchor.is_none() {
            self.anchor.clone_from(&self.focus);
            self.folders.anchor.clone_from(&self.folders.focus);
        }
    }

    pub(in crate::app) fn refresh_folders(
        &mut self,
        before: &[LayerFolder],
        after: &[LayerFolder],
    ) {
        let f = &mut self.folders;
        // Folder rename, undo and redo preserve the table position.
        if before.len() == after.len() {
            let mut changes = before.iter().zip(after).filter(|(a, b)| a.name != b.name);
            if let Some((a, b)) = changes.next()
                && changes.next().is_none()
            {
                for set in [&mut f.collapsed, &mut f.selected] {
                    if set.remove(&a.name) {
                        set.insert(b.name.clone());
                    }
                }
                for key in [&mut f.anchor, &mut f.focus] {
                    if key.as_ref() == Some(&a.name) {
                        *key = Some(b.name.clone());
                    }
                }
            }
        }
        let live: std::collections::HashSet<_> = after.iter().map(|r| &r.name).collect();
        f.collapsed.retain(|name| live.contains(name));
        f.selected.retain(|name| live.contains(name));
        f.anchor = f.anchor.take().filter(|name| live.contains(name));
        f.focus = f.focus.take().filter(|name| live.contains(name));
        if let Some(name) = f.created.take().filter(|name| live.contains(name)) {
            self.single_folder(&name);
        }
    }

    fn single_folder(&mut self, folder: &str) {
        self.names.clear();
        self.focus = None;
        self.anchor = None;
        self.folders.selected.clear();
        self.folders.selected.insert(folder.to_owned());
        self.folders.anchor = Some(folder.to_owned());
        self.folders.focus = self.folders.anchor.clone();
    }

    fn selected_row(&self, item: &TreeRow) -> bool {
        if item.layer.is_some() {
            self.names.contains(&item.name)
        } else {
            self.folders.selected.contains(&item.name)
        }
    }

    pub(super) fn pick_tree(&mut self, item: &TreeRow, rows: &[TreeRow], mods: egui::Modifiers) {
        let toggle = mods.command || mods.ctrl;
        let anchor = rows.iter().position(|r| {
            if r.layer.is_some() {
                self.anchor.as_ref() == Some(&r.name)
            } else {
                self.folders.anchor.as_ref() == Some(&r.name)
            }
        });
        if !toggle {
            self.names.clear();
            self.folders.selected.clear();
        }
        if mods.shift
            && let Some(a) = anchor
            && let Some(b) = rows
                .iter()
                .position(|r| r.layer == item.layer && r.name == item.name)
        {
            for row in &rows[a.min(b)..=a.max(b)] {
                if row.layer.is_some() {
                    self.names.insert(row.name.clone());
                } else {
                    self.folders.selected.insert(row.name.clone());
                }
            }
        } else {
            self.anchor = item.layer.map(|_| item.name.clone());
            self.folders.anchor = item.layer.is_none().then(|| item.name.clone());
            let set = if item.layer.is_some() {
                &mut self.names
            } else {
                &mut self.folders.selected
            };
            if !toggle || !set.remove(&item.name) {
                set.insert(item.name.clone());
            }
        }
        self.focus = if item.layer.is_some() && self.names.contains(&item.name) {
            Some(item.name.clone())
        } else {
            self.names.first().cloned()
        };
        self.folders.focus = if item.layer.is_none() && self.folders.selected.contains(&item.name) {
            Some(item.name.clone())
        } else if self.focus.is_none() {
            self.folders.selected.first().cloned()
        } else {
            None
        };
    }
}

impl Workbench {
    pub(super) fn filtering_layers(&self) -> bool {
        self.layer_filter != LayerFilter::default() || !self.layer_search.trim().is_empty()
    }

    pub(in crate::app) fn layer_tree_rows(&mut self, search: &str) -> Vec<TreeRow> {
        if !self.prepare_layer_usage() {
            return Vec::new();
        }
        #[cfg(target_arch = "wasm32")]
        let empty = std::collections::HashSet::new();
        #[cfg(target_arch = "wasm32")]
        let (used, held) = (&empty, &empty);
        #[cfg(not(target_arch = "wasm32"))]
        let (used, held) = (&self.layer_usage.used, &self.layer_usage.held);
        let query = self.layer_filter.query(search, &self.layer_rows.marked, used, held);
        let filtering = query.active();
        let folders = &self.layer_folders;
        let root = folders.len();
        let mut rows = Vec::new();
        let mut children: Vec<_> = (0..=root).map(|_| Children::default()).collect();
        let index: HashMap<_, _> = folders
            .iter()
            .enumerate()
            .map(|(i, f)| (&f.name, i))
            .collect();
        let parent = |p: &Option<String>| {
            p.as_ref()
                .and_then(|n| index.get(n))
                .copied()
                .unwrap_or(root)
        };
        for (i, f) in folders.iter().enumerate() {
            children[parent(&f.parent)].folders.push(i);
        }
        for &i in self.layer_order.indices(&self.layers) {
            let layer = &self.layers[i];
            if folders.is_empty() || layer.name == DEFAULT_LAYER {
                if query.matches_layer(layer) {
                    rows.push(TreeRow {
                        layer: Some(i),
                        name: layer.name.clone(),
                        depth: 0,
                        summary: Summary::default(),
                    });
                }
            } else {
                children[parent(&layer.folder)].layers.push(i);
            }
        }
        let tree = Tree {
            folders,
            layers: &self.layers,
            children,
            selection: &self.layer_rows,
            query,
        };
        tree.append(root, 0, !filtering, &mut rows);
        if filtering {
            self.layer_rows.retain_filtered_rows(&rows);
        }
        rows
    }

    pub(super) fn folder_writable(&self) -> bool {
        self.is_native()
            && !self.busy
            && self.edit_path.is_empty()
            && self.session.is_some()
            && self.modeling.revision().is_some()
    }

    pub(in crate::app) fn new_layer_parent(&self) -> Option<String> {
        if !self.is_native() || self.panel != Panel::Layers || !self.edit_path.is_empty() {
            return None;
        }
        self.layer_rows.folders.focus.clone().or_else(|| {
            let name = self.layer_rows.focus.as_ref()?;
            self.layers.iter().find(|l| &l.name == name)?.folder.clone()
        })
    }

    pub(super) fn layer_folder_heading(&mut self, ui: &mut Ui) {
        if !self.is_native() || !self.edit_path.is_empty() && self.layer_folders.is_empty() {
            self.panel_heading(ui, self.t("Layers", "图层"));
            return;
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.t("Layers", "图层")).font(chrome::medium(20.)));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let add = self.icon_button(
                    ui,
                    "folder_add",
                    self.t("New folder", "新建目录"),
                    self.folder_writable(),
                );
                qa(ui, "qa-folder-new", &add);
                if add.clicked() {
                    self.start_folder_editor(None, self.new_layer_parent());
                }
                if self.edit_path.is_empty() {
                    self.all_layer_print_menu(ui);
                }
                if !self.layer_folders.is_empty() {
                    let collapse = self.layer_rows.folders.collapsed.is_empty();
                    let label = if collapse {
                        self.t("Collapse all", "全部折叠")
                    } else {
                        self.t("Expand all", "全部展开")
                    };
                    let button = ui.add_enabled(
                        !self.filtering_layers(),
                        egui::Button::new(label),
                    );
                    qa(ui, "qa-folder-expand-all", &button);
                    if button.clicked() {
                        let folded = &mut self.layer_rows.folders.collapsed;
                        if collapse {
                            folded.extend(self.layer_folders.iter().map(|f| f.name.clone()));
                        } else {
                            folded.clear();
                        }
                    }
                }
            });
        });
        ui.add_space(12.);
    }

    pub(super) fn start_folder_editor(&mut self, rename: Option<String>, parent: Option<String>) {
        if !self.folder_writable() {
            return;
        }
        let value = rename.clone().unwrap_or_else(|| {
            let prefix = self.t("Folder", "目录");
            (1..)
                .map(|n| format!("{prefix} {n}"))
                .find(|name| !self.layer_folders.iter().any(|f| &f.name == name))
                .unwrap()
        });
        self.layer_rows.folders.editor = Some(FolderEditor {
            session: self.session.clone(),
            revision: self.modeling.revision().map(str::to_owned),
            rename,
            parent,
            value,
            preedit: None,
            focus: true,
        });
    }

    pub(super) fn layer_folder_editor(&mut self, ui: &mut Ui) {
        let Some(mut editor) = self.layer_rows.folders.editor.take() else {
            return;
        };
        if !self.folder_writable()
            || editor.session != self.session
            || editor.revision.as_deref() != self.modeling.revision()
        {
            return;
        }
        let label = if editor.rename.is_some() {
            self.t("Rename folder", "重命名目录")
        } else {
            self.t("New folder", "新建目录")
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).font(chrome::medium(16.0)));
            if let Some(parent) = &editor.parent {
                let path = RichText::new(format!("  /  {parent}")).color(chrome::colors(ui).muted);
                ui.add(egui::Label::new(path).truncate()).on_hover_text(parent);
            }
        });
        let field = egui::TextEdit::singleline(&mut editor.value)
            .char_limit(120)
            .desired_width(f32::INFINITY);
        let id = ui.make_persistent_id("layer-folder-editor");
        let uninterrupted = ui.input(|i| self.uninterrupted_input(i));
        let (input, pending) = crate::app::annotations::composed_text_input(
            ui, id, field, &mut editor.preedit, uninterrupted,
        );
        qa(ui, "qa-folder-input", &input);
        if std::mem::take(&mut editor.focus) {
            input.request_focus();
            input.scroll_to_me(None);
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), input.id) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(editor.value.chars().count()),
                    )));
                state.store(ui.ctx(), input.id);
            }
        }
        let name = editor.value.trim();
        let duplicate = self.layer_folders.iter().any(|f| f.name == name);
        let valid = !pending && !name.is_empty() && !duplicate && !name.chars().any(char::is_control);
        if duplicate && editor.rename.as_deref() != Some(name) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                self.t("Folder name in use", "目录名已使用"),
            );
        }
        let mut save = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
        ui.horizontal(|ui| {
            let size = Vec2::new(76.0, 28.0);
            let apply = chrome::dialog_primary(self.t("Save", "保存")).min_size(size);
            save |= ui.add_enabled(valid, apply).clicked();
            cancel |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")).min_size(size))
                .clicked();
        });
        if cancel {
            return;
        }
        if save && valid {
            let edit = if let Some(old) = editor.rename {
                json!({"kind":"rename","name":old,"new_name":name})
            } else {
                self.layer_rows.folders.created = Some(name.to_owned());
                self.layer_search.clear();
                self.layer_filter = LayerFilter::default();
                if let Some(folder) = &editor.parent {
                    self.layer_rows.folders.collapsed.remove(folder);
                }
                json!({"kind":"create","name":name,"parent":editor.parent})
            };
            self.edit_folder(ui.ctx(), edit);
        } else {
            self.layer_rows.folders.editor = Some(editor);
        }
    }

    fn edit_folder(&mut self, ctx: &Context, edit: serde_json::Value) {
        if self.folder_writable() {
            self.edit(ctx, json!({"op":"edit_layer_folder","edit":edit}));
        }
    }

    pub(super) fn layer_folder_row(
        &mut self,
        ui: &mut Ui,
        item: &TreeRow,
        rows: &[TreeRow],
        reveal: &mut bool,
    ) {
        let name = &item.name;
        ui.push_id(("layer folder", name), |ui| {
            let selected = self.layer_rows.folders.selected.contains(name);
            let writable = self.folder_writable();
            let (row, rect) = collection_row(ui, name, selected, 84., writable);
            let filtering = self.filtering_layers();
            let open = filtering || !self.layer_rows.folders.collapsed.contains(name);
            let indent = item.indent(row.rect.width());
            let toggle_rect = Rect::from_center_size(
                rect.left_center() + Vec2::new(indent + 11., 0.),
                Vec2::new(22., rect.height()),
            );
            let toggle = ui.interact(
                toggle_rect,
                ui.id().with("toggle"),
                if filtering {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            toggle.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::CollapsingHeader,
                    !filtering,
                    open,
                    name,
                )
            });
            chevron(ui.painter(), toggle_rect.center(), open);
            if toggle.clicked() && !self.layer_rows.folders.collapsed.remove(name) {
                self.layer_rows.folders.collapsed.insert(name.clone());
            }
            if let Some(image) = self.icons.image("tree-folder", 16.) {
                image.paint_at(
                    ui,
                    Rect::from_center_size(
                        rect.left_center() + Vec2::new(indent + 31., 0.),
                        Vec2::splat(16.),
                    ),
                );
            }
            let marked = item.summary.marked && !open;
            let marker = row.rect.right_center() - Vec2::new(8., 0.);
            let label = if marked {
                ui.painter().circle_filled(marker, 4., chrome::colors(ui).marker);
                if *reveal {
                    *reveal = false;
                    if !ui.clip_rect().contains_rect(row.rect) {
                        row.scroll_to_me(None);
                    }
                }
                row.rect.with_max_x(row.rect.right() - 15.)
            } else {
                row.rect
            };
            row_label(
                ui,
                label,
                &outliner_display_name(name),
                indent + 44.,
                chrome::medium(15.),
                chrome::colors(ui).ink,
            );
            egui::Tooltip::for_enabled(&row).show(|ui| {
                ui.label(name);
                ui.label(if self.chinese {
                    format!("{} 个图层", item.summary.count)
                } else {
                    format!("Layers · {}", item.summary.count)
                });
                if marked {
                    ui.label(self.t("Contains selected items", "包含选中项"));
                }
                if item.summary.count != 0 && item.summary.printable != item.summary.count {
                    let off = item.summary.count - item.summary.printable;
                    ui.label(if self.chinese {
                        format!("{off} 个图层标记为不打印")
                    } else {
                        format!("Marked unprinted · {off}")
                    });
                }
            });
            if row.clicked() {
                row.request_focus();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.layer_rows.keyboard_row = Some(row.id);
                    self.layer_rows.rename_click = None;
                }
                let mods = ui.input(|i| i.modifiers);
                self.layer_rows.pick_tree(item, rows, mods);
                if row.double_clicked() && mods.is_none() {
                    self.start_folder_editor(Some(name.clone()), None);
                }
            }
            self.layer_folder_drag(ui, &row, item, Some(name));
            let enabled = writable && item.summary.count > 0;
            let shown = item.summary.visible > 0 || item.summary.count == 0;
            let locked = item.summary.locked == item.summary.count && item.summary.count > 0;
            let batch = filtering && self.layer_rows.folder_batch(item);
            let eye = self.row_icon(
                ui,
                row_control(rect, 2),
                if shown {
                    "tree-eye"
                } else {
                    "tree-inherited_eye_off"
                },
                if batch && shown {
                    self.t("Hide matching layers in selection", "隐藏所选行中的匹配图层")
                } else if batch {
                    self.t("Show matching layers in selection", "显示所选行中的匹配图层")
                } else if filtering && shown {
                    self.t("Hide folder layers, including filtered rows", "隐藏目录内所有图层，含筛选外的行")
                } else if filtering {
                    self.t("Show folder layers, including filtered rows", "显示目录内所有图层，含筛选外的行")
                } else if shown {
                    self.t("Hide layers in folder", "隐藏目录内的图层")
                } else {
                    self.t("Show layers in folder", "显示目录内的图层")
                },
                enabled,
            );
            let lock = self.row_icon(
                ui,
                row_control(rect, 1),
                if locked {
                    "tree-lock"
                } else {
                    "tree-lock_open"
                },
                if batch && locked {
                    self.t("Unlock matching layers in selection", "解锁所选行中的匹配图层")
                } else if batch {
                    self.t("Lock matching layers in selection", "锁定所选行中的匹配图层")
                } else if filtering && locked {
                    self.t("Unlock folder layers, including filtered rows", "解锁目录内所有图层，含筛选外的行")
                } else if filtering {
                    self.t("Lock folder layers, including filtered rows", "锁定目录内所有图层，含筛选外的行")
                } else if locked {
                    self.t("Unlock layers in folder", "解锁目录内的图层")
                } else {
                    self.t("Lock layers in folder", "锁定目录内的图层")
                },
                enabled,
            );
            let options = self.row_icon(
                ui,
                row_control(rect, 0),
                "panel_options",
                self.t("Folder actions", "目录操作"),
                writable,
            );
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                for (button, pos) in [
                    ("row", row.rect.center()),
                    ("toggle", toggle_rect.center()),
                    ("eye", eye.rect.center()),
                    ("lock", lock.rect.center()),
                    ("marker", marker),
                    ("options", options.rect.center()),
                ] {
                    d.insert_temp(egui::Id::new(format!("qa-folder-{button}-{name}")), pos);
                }
                d.insert_temp(egui::Id::new(format!("qa-folder-marked-{name}")), marked);
                d.insert_temp(egui::Id::new(format!("qa-folder-open-{name}")), open);
                d.insert_temp(
                    egui::Id::new(format!("qa-folder-printable-{name}")),
                    item.summary.printable > 0 || item.summary.count == 0,
                );
            });
            if eye.clicked() || lock.clicked() {
                self.layer_tree_switch(
                    ui.ctx(),
                    item,
                    rows,
                    eye.clicked().then_some(!shown),
                    lock.clicked().then_some(!locked),
                );
            }
            if !writable {
                return;
            }
            let mut menu = |ui: &mut Ui| {
                let layer = ui.button(self.t("New layer in folder…", "在此目录新建图层…"));
                #[cfg(any(test, feature = "qa-benchmark"))]
                qa(ui, &format!("qa-folder-new-layer-{name}"), &layer);
                if layer.clicked() {
                    self.layer_rows.single_folder(name);
                    self.layer_rows.folders.collapsed.remove(name);
                    self.run(ui.ctx(), Action::NewLayer);
                    ui.close();
                }
                let add = ui.button(self.t("New subfolder…", "新建子目录…"));
                qa(ui, &format!("qa-folder-add-{name}"), &add);
                if add.clicked() {
                    self.start_folder_editor(None, Some(name.clone()));
                    ui.close();
                }
                let rename = ui.button(self.t("Rename…", "重命名…"));
                qa(ui, &format!("qa-folder-rename-{name}"), &rename);
                if rename.clicked() {
                    self.start_folder_editor(Some(name.clone()), None);
                    ui.close();
                }
                self.layer_print_menu_item(ui, item, rows);
                self.layer_folder_move_menu(ui, item);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ui.separator();
                    let remove = ui.button(self.t("Remove folder…", "移除目录…"));
                    qa(ui, &format!("qa-folder-remove-{name}"), &remove);
                    if remove.clicked() {
                        self.confirm_layer_folder_removal(ui.ctx(), name.clone());
                        ui.close();
                    }
                }
            };
            chrome::menu(&options).show(&mut menu);
            chrome::context_menu(&row).show(menu);
        });
    }

    pub(super) fn layer_tree_switch(
        &mut self,
        ctx: &Context,
        item: &TreeRow,
        rows: &[TreeRow],
        visible: Option<bool>,
        locked: Option<bool>,
    ) {
        // A folder and a layer may share a name. Expand the batch only if
        // the clicked row itself belongs to it, including its row type.
        if !self.layer_rows.selected_row(item) {
            if item.layer.is_none() {
                self.layer_rows.single_folder(&item.name);
            } else if item.name != self.active_layer || !self.layer_rows.uses_drawing_layer() {
                self.layer_rows.single(&item.name);
            }
        }
        if item.layer.is_some() && self.layer_rows.folders.selected.is_empty() {
            let command = if let Some(on) = visible {
                json!({"op":"layer_visible","layer":item.name,"visible":on})
            } else {
                json!({"op":"layer_lock","layer":item.name,"locked":locked})
            };
            self.edit_layer_rows(ctx, command);
        } else if item.layer.is_none() && self.layer_rows.folders.selected.len() == 1 && self.layer_rows.names.is_empty() {
            self.edit_folder(
                ctx,
                json!({"kind":"state","name":item.name,"visible":visible,"locked":locked}),
            );
        } else {
            let names = self.selected_layer_tree_names(rows);
            self.switch_layers(ctx, LayerSwitch::Selection(names, visible, locked));
        }
    }

    // Isolation and multi-row flag actions share the same expansion.
    // A matching folder never adds filtered-out children to the batch.
    pub(super) fn selected_layer_tree_names(&self, rows: &[TreeRow]) -> BTreeSet<String> {
        let mut names = self.layer_rows.names.clone();
        if !self.layer_rows.folders.selected.is_empty() {
            self.include_folder_layers(&mut names, &self.layer_rows.folders.selected);
        }
        if self.filtering_layers() {
            let shown: std::collections::HashSet<_> = rows.iter()
                .filter(|r| r.layer.is_some()).map(|r| r.name.as_str()).collect();
            names.retain(|n| shown.contains(n.as_str()));
        }
        names
    }

    fn include_folder_layers(&self, names: &mut BTreeSet<String>, folders: &BTreeSet<String>) {
        let paths = Parents::new(&self.layer_folders);
        for layer in &self.layers {
            if paths.within(layer.folder.as_deref(), folders) {
                names.insert(layer.name.clone());
            }
        }
    }

    pub(super) fn print_flag_hint(&self) -> &'static str {
        self.t(
            "This layer flag is saved with the model. Native sheet output is not yet available.",
            "此图层标记随模型保存。原生图纸输出尚未开放。",
        )
    }

    pub(super) fn set_layer_printable(
        &mut self,
        ctx: &Context,
        names: BTreeSet<String>,
        printable: bool,
    ) {
        if !self.folder_writable() || names.is_empty() {
            return;
        }
        if names.len() > formo_api::MAX_OBJECT_EDITS {
            let limit = formo_api::MAX_OBJECT_EDITS;
            self.error = Some(if self.chinese {
                format!("一次最多修改 {limit} 个图层的打印标记。")
            } else {
                format!("Change print flags on at most {limit} layers at a time.")
            });
            return;
        }
        self.edit(ctx, json!({"op":"layer_print","layers":names,"printable":printable}));
    }

    fn all_layer_print_menu(&mut self, ui: &mut Ui) {
        let button = self.icon_button(
            ui,
            "sheet_pages",
            self.t("Layer print flags", "图层打印标记"),
            self.folder_writable() && !self.layers.is_empty(),
        );
        qa(ui, "qa-layer-print-menu", &button);
        let menu = chrome::menu(&button).width(268.);
        #[cfg(not(target_arch = "wasm32"))]
        let menu = menu.id(button.id.with((
            "layer print",
            &self.session,
            self.modeling.document_id(),
            self.modeling.revision(),
        )));
        #[cfg(not(target_arch = "wasm32"))]
        let legend = menu.get_id().with("legend");
        menu.show(|ui| {
            let all = self.layers.iter().all(|layer| layer.printable);
            let toggle = ui.button(if all {
                self.t("Mark all layers unprinted", "标记所有图层为不打印")
            } else {
                self.t("Mark all layers printable", "标记所有图层为可打印")
            });
            qa(ui, "qa-layer-all-print", &toggle);
            if toggle.clicked() {
                let names = self.layers.iter().map(|l| l.name.clone()).collect();
                self.set_layer_printable(ui.ctx(), names, !all);
                ui.close();
            }
            ui.separator();
            let scope = self.t(
                "Includes hidden, locked and filtered-out layers.",
                "包含隐藏、锁定和筛选外的图层。",
            );
            for text in [scope, self.print_flag_hint()] {
                ui.add(egui::Label::new(RichText::new(text).color(chrome::colors(ui).muted)).wrap());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                ui.separator();
                let preview = ui.button(self.t("Layer legend preview", "图层图例预览"));
                qa(ui, "qa-layer-legend", &preview);
                if preview.clicked() {
                    ui.close();
                    egui::Popup::open_id(ui.ctx(), legend);
                }
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        self.layer_legend_preview(&button, legend);
    }

    pub(super) fn layer_print_menu_item(&mut self, ui: &mut Ui, item: &TreeRow, rows: &[TreeRow]) {
        // Qt decides the direction from the clicked layer, or from any
        // printable target for a folder. Right-click keeps row selection.
        let batch = self.layer_rows.selected_row(item)
            && self.layer_rows.names.len() + self.layer_rows.folders.selected.len() > 1;
        let names = if batch {
            self.selected_layer_tree_names(rows)
        } else if item.layer.is_some() {
            BTreeSet::from([item.name.clone()])
        } else {
            let mut names = BTreeSet::new();
            self.include_folder_layers(&mut names, &BTreeSet::from([item.name.clone()]));
            names
        };
        let currently_on = if let Some(index) = item.layer {
            self.layers[index].printable
        } else {
            self.layers.iter().any(|l| l.printable && names.contains(&l.name))
        };
        let label = match (batch, item.layer.is_some(), currently_on) {
            (true, _, true) => self.t("Mark selected unprinted", "标记所选图层为不打印"),
            (true, _, false) => self.t("Mark selected printable", "标记所选图层为可打印"),
            (_, false, true) => self.t("Mark layers unprinted", "标记目录内图层为不打印"),
            (_, false, false) => self.t("Mark layers printable", "标记目录内图层为可打印"),
            (_, true, true) => self.t("Mark unprinted", "标记为不打印"),
            (_, true, false) => self.t("Mark printable", "标记为可打印"),
        };
        let toggle = ui.add_enabled(self.folder_writable() && !names.is_empty(), egui::Button::new(label));
        #[cfg(any(test, feature = "qa-benchmark"))]
        {
            let kind = if item.layer.is_some() { "layer" } else { "folder" };
            qa(ui, &format!("qa-{kind}-print-{}", item.name), &toggle);
        }
        if toggle.clicked() {
            self.set_layer_printable(ui.ctx(), names, !currently_on);
            ui.close();
        }
        egui::Tooltip::for_enabled(&toggle).show(|ui| {
            if self.filtering_layers() {
                if batch {
                    ui.label(self.t("Matching layers only", "仅影响匹配图层"));
                } else if item.layer.is_none() {
                    ui.label(self.t("Includes filtered-out layers", "含筛选外的图层"));
                }
            }
            ui.label(self.print_flag_hint());
        });
    }

    fn filtered_move_hint(&self) -> &'static str {
        self.t(
            "Clear the filter to move several rows including a folder.",
            "清空筛选后可批量移动含目录的选中行。",
        )
    }

    fn folder_drag(&self, item: &TreeRow) -> FolderDrag {
        let mut folders = BTreeSet::new();
        let mut layers = BTreeSet::new();
        if self.layer_rows.selected_row(item) {
            folders.clone_from(&self.layer_rows.folders.selected);
            layers.clone_from(&self.layer_rows.names);
        } else if item.layer.is_some() {
            layers.insert(item.name.clone());
        } else {
            folders.insert(item.name.clone());
        }
        layers.remove(DEFAULT_LAYER);
        // Moving an ancestor already carries its entire subtree.
        let paths = Parents::new(&self.layer_folders);
        let moving = folders.clone();
        folders.retain(|n| !paths.within(paths.parent(n), &moving));
        // Resolve the payload once, including destinations that would create
        // a cycle or leave every selected row exactly where it is.
        let mut blocked = BTreeSet::new();
        let mut origins = BTreeSet::new();
        for folder in &self.layer_folders {
            if paths.within(Some(&folder.name), &folders) {
                blocked.insert(Some(folder.name.clone()));
            }
            if folders.contains(&folder.name) {
                origins.insert(folder.parent.clone());
            }
        }
        for layer in &self.layers {
            if layers.contains(&layer.name) {
                if paths.within(layer.folder.as_deref(), &moving) {
                    layers.remove(&layer.name);
                } else {
                    origins.insert(layer.folder.clone());
                }
            }
        }
        if origins.len() == 1 {
            blocked.extend(origins);
        }
        FolderDrag {
            folders,
            layers,
            blocked,
            session: self.session.clone(),
            revision: self.modeling.revision().map(str::to_owned),
        }
    }

    fn can_move_folder_rows(&self, drag: &FolderDrag, parent: Option<&str>) -> bool {
        if !self.folder_writable()
            || drag.session != self.session
            || drag.revision.as_deref() != self.modeling.revision()
        {
            return false;
        }
        !(drag.folders.is_empty() && drag.layers.is_empty())
            && !drag.blocked.contains(&parent.map(str::to_owned))
    }

    fn move_folder_rows(&mut self, ctx: &Context, drag: &FolderDrag, parent: Option<&str>) {
        if let Some(name) = parent {
            self.layer_rows.folders.collapsed.remove(name);
        }
        self.edit_folder(
            ctx,
            json!({"kind":"move","folders":drag.folders,"layers":drag.layers,"parent":parent}),
        );
    }

    pub(super) fn layer_folder_drag(
        &mut self,
        ui: &Ui,
        row: &egui::Response,
        item: &TreeRow,
        target: Option<&str>,
    ) {
        if !self.folder_writable() {
            return;
        }
        if self.filtering_layers() && self.layer_rows.folder_batch(item) {
            row.clone().on_hover_text(self.filtered_move_hint());
            if row.drag_started_by(egui::PointerButton::Primary) {
                self.command_notice = Some((ui.input(|i| i.time) + 4., self.filtered_move_hint().into()));
            }
            if row.dragged_by(egui::PointerButton::Primary) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            }
        } else if row.drag_started_by(egui::PointerButton::Primary) {
            egui::DragAndDrop::set_payload(ui.ctx(), self.folder_drag(item));
        }
        if let Some(drag) = row.dnd_hover_payload::<FolderDrag>()
            && self.can_move_folder_rows(&drag, target)
        {
            ui.painter().rect_stroke(
                row.rect,
                0.,
                Stroke::new(2_f32, chrome::colors(ui).marker),
                egui::StrokeKind::Inside,
            );
            if row.dnd_release_payload::<FolderDrag>().is_some() {
                self.move_folder_rows(ui.ctx(), &drag, target);
            }
        }
    }

    pub(super) fn layer_folder_move_menu(&mut self, ui: &mut Ui, item: &TreeRow) {
        if !self.folder_writable() {
            return;
        }
        let title = self.t("Move to folder", "移入目录");
        if self.filtering_layers() && self.layer_rows.folder_batch(item) {
            ui.add_enabled(false, egui::Button::new(title))
                .on_disabled_hover_text(self.filtered_move_hint());
            return;
        }
        let popup = ui.menu_button(title, |ui| {
            let drag = self.folder_drag(item);
            let places: Vec<_> = std::iter::once(None)
                .chain(self.layer_folders.iter().map(|f| Some(f.name.clone())))
                .collect();
            egui::ScrollArea::vertical()
                .max_height(chrome::menu_list_height(280.))
                .show(ui, |ui| {
                    for name in &places {
                        let parent = name.as_deref();
                        let label = parent.unwrap_or(self.t("Top level", "移到顶层"));
                        let button = ui.add_enabled(
                            self.can_move_folder_rows(&drag, parent),
                            egui::Button::new(label),
                        );
                        #[cfg(any(test, feature = "qa-benchmark"))]
                        qa(
                            ui,
                            &parent.map_or_else(
                                || "qa-folder-root".into(),
                                |n| format!("qa-folder-target-{n}"),
                            ),
                            &button,
                        );
                        if button.clicked() {
                            self.move_folder_rows(ui.ctx(), &drag, parent);
                            ui.close();
                        }
                    }
                });
        });
        qa(ui, "qa-folder-move", &popup.response);
    }
}

struct FolderDrag {
    folders: BTreeSet<String>,
    layers: BTreeSet<String>,
    blocked: BTreeSet<Option<String>>,
    session: Option<String>,
    revision: Option<String>,
}

struct Parents<'a>(HashMap<&'a str, Option<&'a str>>);

impl<'a> Parents<'a> {
    fn new(folders: &'a [LayerFolder]) -> Self {
        Self(
            folders
                .iter()
                .map(|f| (f.name.as_str(), f.parent.as_deref()))
                .collect(),
        )
    }

    fn parent(&self, name: &str) -> Option<&'a str> {
        self.0.get(name).copied().flatten()
    }

    fn within(&self, name: Option<&str>, folders: &BTreeSet<String>) -> bool {
        let mut current = name;
        for _ in 0..=self.0.len() {
            let Some(at) = current else { return false };
            if folders.contains(at) {
                return true;
            }
            current = self.parent(at);
        }
        true
    }
}

pub(super) fn qa(_ui: &Ui, _key: &str, _response: &egui::Response) {
    #[cfg(any(test, feature = "qa-benchmark"))]
    if _ui.is_rect_visible(_response.rect) {
        _ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(_key), _response.rect.center()));
    }
}
