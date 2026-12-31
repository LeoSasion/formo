use std::collections::HashSet;

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde_json::json;

use super::{Action, Panel, Workbench, actions::NameTarget, inspector};
use crate::{
    api::{SavedView, SceneFolder},
    chrome,
};

pub(super) struct SceneBrowser {
    pub(super) folders: Vec<SceneFolder>,
    chosen_folder: Option<SceneLocation>,
    collapsed: HashSet<String>,
    search: String,
    pub(super) thumbnails: bool,
}

impl Default for SceneBrowser {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            chosen_folder: None,
            collapsed: HashSet::new(),
            search: String::new(),
            thumbnails: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum SceneDrag {
    Folder(String),
    View(String),
}

enum SceneRow {
    Folder(String, usize),
    View(SavedView, usize),
}

enum SceneLocation {
    Root,
    Folder(String),
}

impl SceneBrowser {
    pub(super) fn update(&mut self, folders: Vec<SceneFolder>, replaced: bool) {
        if replaced {
            self.search.clear();
            self.chosen_folder = None;
            self.collapsed.clear();
        }
        if let Some(SceneLocation::Folder(name)) = &self.chosen_folder
            && !folders.iter().any(|folder| &folder.name == name)
        {
            self.chosen_folder = None;
        }
        self.collapsed
            .retain(|name| folders.iter().any(|folder| &folder.name == name));
        self.folders = folders;
    }

    pub(super) fn choose_folder(&mut self, name: &str) {
        self.chosen_folder = Some(SceneLocation::Folder(name.to_owned()));
    }

    fn searching(&self) -> bool {
        !self.search.trim().is_empty()
    }

    fn expanded(&self, folder: &str) -> bool {
        // A matching folder clears the query passed to its descendants.
        // Keep the whole matching subtree open without changing saved folds.
        self.searching() || !self.collapsed.contains(folder)
    }

    fn rows(&self, views: &[SavedView]) -> Vec<SceneRow> {
        let search = self.search.trim().to_lowercase();
        let mut rows = Vec::new();
        self.append_rows(views, None, 0, &search, &mut rows);
        rows
    }

    fn append_rows(
        &self,
        views: &[SavedView],
        folder: Option<&str>,
        depth: usize,
        search: &str,
        rows: &mut Vec<SceneRow>,
    ) {
        for child in self
            .folders
            .iter()
            .filter(|entry| entry.parent.as_deref() == folder)
        {
            let before = rows.len();
            let matches = child.name.to_lowercase().contains(search);
            rows.push(SceneRow::Folder(child.name.clone(), depth));
            if self.expanded(&child.name) {
                self.append_rows(
                    views,
                    Some(&child.name),
                    depth + 1,
                    if matches { "" } else { search },
                    rows,
                );
            }
            if !matches && rows.len() == before + 1 {
                rows.pop();
            }
        }
        for view in views.iter().filter(|view| view.folder.as_deref() == folder) {
            if view.name.to_lowercase().contains(search) {
                rows.push(SceneRow::View(view.clone(), depth));
            }
        }
    }

    fn parent(&self, name: &str) -> Option<&str> {
        self.folders
            .iter()
            .find(|folder| folder.name == name)
            .and_then(|folder| folder.parent.as_deref())
    }
}

impl Workbench {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn confirm_scene_removal(&mut self, name: &str, id: Option<&str>) {
        if let (Some(session), Some(base)) = (&self.session, self.modeling.revision())
            && !self.busy
            && self.edit_path.is_empty()
        {
            self.dialog = Some(super::actions::Dialog::RemoveScene {
                session: session.clone(),
                base: base.to_owned(),
                name: name.to_owned(),
                id: id.map(str::to_owned),
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn scene_removal_form(
        &mut self,
        ui: &mut Ui,
        session: &str,
        base: &str,
        name: &str,
        id: Option<&str>,
    ) -> bool {
        ui.set_width(chrome::dialog_width(ui.ctx(), 368.0));
        let current = self.session.as_deref() == Some(session)
            && self.modeling.revision() == Some(base)
            && self.edit_path.is_empty()
            && !self.busy;
        let title = if id.is_some() {
            self.t("Delete Scene", "删除场景")
        } else {
            self.t("Delete Folder", "删除文件夹")
        };
        chrome::dialog_title(
            ui,
            if id.is_some() {
                self.t("Delete this scene?", "删除这个场景？")
            } else {
                self.t("Delete this folder?", "删除这个文件夹？")
            },
        );
        ui.label(name);
        if id.is_none() {
            ui.label(self.t(
                "Scenes and subfolders move up one level.",
                "其中的场景和子文件夹会移到上一级。",
            ));
        }
        if !current {
            ui.label(self.t(
                "The document changed. Review the selection again.",
                "文档已更改，请重新选择。",
            ));
        }
        let mut done = false;
        chrome::dialog_actions(ui, |ui| {
            if ui
                .add_enabled(current, chrome::dialog_primary(title))
                .clicked()
            {
                let edit = match id {
                    Some(key) => formo_api::SceneEdit::Remove { id: key.to_owned() },
                    None => formo_api::SceneEdit::RemoveFolder {
                        folder: name.to_owned(),
                    },
                };
                self.native_snapshot(
                    ui.ctx(),
                    crate::native::Job::ConfirmedScene {
                        session: session.to_owned(),
                        base: base.to_owned(),
                        edit,
                    },
                    super::Update::Edited {
                        select_result: false,
                        line: false,
                    },
                );
                done = true;
            }
            done |= ui
                .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                .clicked();
        });
        done
    }

    pub(super) fn scene_destination(&self) -> Option<String> {
        if self.panel == Panel::Scenes
            && let Some(location) = &self.scene_browser.chosen_folder
        {
            return match location {
                SceneLocation::Root => None,
                SceneLocation::Folder(name) => Some(name.clone()),
            };
        }
        self.views
            .iter()
            .find(|view| Some(&view.id) == self.current_view.as_ref())
            .and_then(|view| view.folder.clone())
    }

    pub(super) fn scene_browser_panel(&mut self, ui: &mut Ui) {
        if self.animation_panel_open() && !self.scene_read_only() {
            self.animation_panel(ui);
            return;
        }
        self.panel_heading(ui, self.t("Scenes", "场景"));
        if self.is_native() && !self.edit_path.is_empty() {
            ui.label(self.t(
                "Leave group editing to manage scenes.",
                "退出组编辑后可管理场景。",
            ));
            ui.add_space(12.);
        }
        let hint = self.t("Search scenes…", "搜索场景…");
        inspector::search_input(
            ui,
            chrome::dialog_input(egui::TextEdit::singleline(&mut self.scene_browser.search)),
            hint,
            Vec2::new(ui.available_width(), 36.0),
            None,
        );
        #[cfg(not(target_arch = "wasm32"))]
        self.sync_scene_thumbnails();
        ui.add_space(12.);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(8.);
            for (shown, key, en, zh) in [
                (true, "scenes_thumbs", "Thumbnails", "缩略图"),
                (false, "scenes_list", "List", "列表"),
            ] {
                let label = self.t(en, zh);
                let active = self.scene_browser.thumbnails == shown;
                let font = FontId::proportional(14.0);
                let text_width = ui
                    .painter()
                    .layout_no_wrap(label.into(), font.clone(), chrome::colors(ui).ink)
                    .size()
                    .x;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(text_width + 42.0, 37.0), Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label)
                });
                ui.painter().add(chrome::horizontal_control_background(
                    &response, rect, active,
                ));
                if let Some(icon) = self.icons.image(key, 16.0) {
                    icon.paint_at(
                        ui,
                        Rect::from_center_size(
                            rect.left_center() + Vec2::new(17.0, 0.0),
                            Vec2::splat(16.0),
                        ),
                    );
                }
                ui.painter().text(
                    rect.left_center() + Vec2::new(30.0, 0.0),
                    Align2::LEFT_CENTER,
                    label,
                    font,
                    chrome::colors(ui).ink,
                );
                if response.clicked() {
                    self.scene_browser.thumbnails = shown;
                }
            }
            if !self.scene_read_only()
                && self
                    .icon_button(
                        ui,
                        "present",
                        self.t("Scene Animation", "场景动画"),
                        !self.busy,
                    )
                    .clicked()
            {
                self.toggle_animation_panel();
            }
        });
        ui.add_space(16.);
        self.scene_browser_root(ui);
        let rows = self.scene_browser.rows(&self.views);
        if rows.is_empty() {
            let label = if !self.scene_browser.searching() {
                self.t("No saved scenes.", "没有已保存的场景。")
            } else {
                self.t("No matching scenes.", "没有匹配的场景。")
            };
            ui.label(RichText::new(label).color(chrome::colors(ui).muted));
        }
        for row in rows {
            match row {
                SceneRow::Folder(folder, depth) => self.scene_folder_row(ui, &folder, depth),
                SceneRow::View(view, depth) => self.scene_view_row(ui, &view, depth),
            }
        }
        if self.scene_read_only() {
            return;
        }
        ui.add_space(16.);
        let label = self.t("New Folder…", "新建文件夹…");
        let folder = egui::Button::opt_image_and_text(
            self.icons.image("folder_add", 24.0),
            Some(label.into()),
        )
        .min_size(Vec2::new(34.0, 32.0))
        .frame_when_inactive(false);
        if ui.add_enabled(self.session.is_some() && !self.busy, folder).clicked() {
            self.create_scene_folder(self.scene_destination());
        }
    }

    pub(super) fn scene_browser_footer(&mut self, ui: &mut Ui) {
        if self.scene_read_only() {
            return;
        }
        ui.horizontal(|ui| {
            let current = self.current_view.clone();
            let action = Action::NewScene;
            let update = self.t("Update scene", "更新场景");
            let add = self.t("Add scene", "添加场景");
            let enabled = self.enabled(action, ui.ctx());
            let update_enabled = enabled && current.is_some();
            if ui
                .add_enabled(
                    update_enabled,
                    chrome::dialog_secondary(update).min_size(Vec2::new(76.0, 28.0)),
                )
                .on_hover_text(self.t("Update current scene", "更新当前场景"))
                .clicked()
                && let Some(id) = &current
            {
                self.edit(
                    ui.ctx(),
                    json!({"op":"scene_update", "id":id, "camera":self.viewport.camera_pose()}),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let button = chrome::dialog_primary(add).min_size(Vec2::new(104.0, 28.0));
                if ui.add_enabled(enabled, button).clicked() {
                    self.run(ui.ctx(), action);
                }
            });
        });
    }

    fn create_scene_folder(&mut self, parent: Option<String>) {
        let base = self.t("Folder", "文件夹");
        let mut name = base.to_owned();
        for index in 2.. {
            if !self
                .scene_browser
                .folders
                .iter()
                .any(|folder| folder.name == name)
            {
                break;
            }
            name = format!("{base} {index}");
        }
        self.name_dialog(NameTarget::NewSceneFolder(parent), name);
    }

    fn scene_read_only(&self) -> bool {
        self.is_native() && !self.edit_path.is_empty()
    }

    fn scene_browser_root(&mut self, ui: &mut Ui) {
        let (rect, row) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 33.0), Sense::click());
        let label = crate::api::document_stem(&self.document_name);
        chrome::reveal_on_focus(ui, &row);
        if !self.document_name.is_empty() {
            row.clone().on_hover_text(&self.document_name);
        }
        if row.clicked() {
            self.scene_browser.chosen_folder = Some(SceneLocation::Root);
        }
        chrome::paint_control(
            ui,
            &row,
            rect,
            matches!(self.scene_browser.chosen_folder, Some(SceneLocation::Root)),
        );
        let count = if self.chinese {
            format!("{} 个场景", self.views.len())
        } else if self.views.len() == 1 {
            "1 scene".to_owned()
        } else {
            format!("{} scenes", self.views.len())
        };
        let center = rect.left_center() + Vec2::new(11.0, 0.0);
        if let Some(image) = self.icons.image("tree-document", 16.0) {
            image.paint_at(ui, Rect::from_center_size(center, Vec2::splat(16.0)));
        }
        let font = FontId::proportional(14.0);
        let reserved = ui
            .painter()
            .layout_no_wrap(count.clone(), font.clone(), chrome::colors(ui).muted)
            .size()
            .x
            + 8.0;
        let name_area = rect.with_max_x((rect.right() - reserved).max(rect.left()));
        inspector::row_text(ui, name_area, label, 25.0, chrome::colors(ui).ink);
        ui.painter().text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            count,
            font,
            chrome::colors(ui).muted,
        );
        row.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        if self.scene_read_only(){return;}
        self.scene_folder_drop(ui, &row, rect, None);
        chrome::context_menu(&row).show(|ui| {
            if ui
                .add_enabled(
                    self.session.is_some() && !self.busy,
                    egui::Button::new(self.t("New Folder…", "新建文件夹…")),
                )
                .clicked()
            {
                self.create_scene_folder(None);
                ui.close();
            }
        });
    }

    fn scene_folder_row(&mut self, ui: &mut Ui, folder: &str, depth: usize) {
        ui.push_id(("scene folder", folder), |ui| {
            let selected = matches!(
                &self.scene_browser.chosen_folder,
                Some(SceneLocation::Folder(name)) if name == folder
            );
            let (row, rect) = inspector::collection_row(ui, folder, selected, 28.0, !self.busy);
            let offset = depth.min(6) as f32 * 12.0;
            if !self.busy && !self.scene_read_only() {
                row.dnd_set_drag_payload(SceneDrag::Folder(folder.to_owned()));
            }
            let disclosure_rect = Rect::from_center_size(
                rect.left_center() + Vec2::new(offset + 11.0, 0.0),
                Vec2::new(20.0, rect.height()),
            );
            let filtering = self.scene_browser.searching();
            // The folder row includes the chevron. A read-only arrow must not
            // redirect the next scene to a different folder.
            if row.clicked()
                && !row.interact_pointer_pos().is_some_and(|p| disclosure_rect.contains(p))
            {
                self.scene_browser.choose_folder(folder);
            }
            let disclosure = ui.interact(
                disclosure_rect,
                ui.id().with("disclosure"),
                if filtering { Sense::hover() } else { Sense::click() },
            );
            let expanded = self.scene_browser.expanded(folder);
            disclosure.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::CollapsingHeader,
                    !filtering,
                    expanded,
                    folder,
                )
            });
            inspector::chevron(ui.painter(), disclosure_rect.center(), expanded);
            if !filtering && disclosure.clicked() && !self.scene_browser.collapsed.remove(folder) {
                self.scene_browser.collapsed.insert(folder.to_owned());
            }
            if let Some(image) = self.icons.image("tree-folder", 16.0) {
                image.paint_at(
                    ui,
                    Rect::from_center_size(
                        rect.left_center() + Vec2::new(offset + 31.0, 0.0),
                        Vec2::splat(16.0),
                    ),
                );
            }
            let row = row.on_hover_text(folder);
            inspector::row_text(ui, row.rect, folder, offset + 45.0, chrome::colors(ui).ink);
            if self.scene_read_only() {
                return;
            }
            self.scene_folder_drop(ui, &row, rect, Some(folder));
            let options = self.row_icon(
                ui,
                inspector::row_control(rect, 0),
                "panel_options",
                self.t("Folder Actions", "文件夹操作"),
                !self.busy,
            );
            let mut menu = |ui: &mut Ui| {
                if ui.button(self.t("New Folder…", "新建文件夹…")).clicked() {
                    self.create_scene_folder(Some(folder.to_owned()));
                    ui.close();
                }
                if ui
                    .button(self.t("Rename Folder…", "重命名文件夹…"))
                    .clicked()
                {
                    self.name_dialog(
                        NameTarget::SceneFolder(folder.to_owned()),
                        folder.to_owned(),
                    );
                    ui.close();
                }
                self.scene_move_menu(ui, &SceneDrag::Folder(folder.to_owned()));
                if ui.button(self.t("Delete Folder", "删除文件夹")).clicked() {
                    if self.is_native() {
                        #[cfg(not(target_arch = "wasm32"))]
                        self.confirm_scene_removal(folder, None);
                    } else {
                        self.edit(
                            ui.ctx(),
                            json!({"op":"scene_folder_delete", "folder":folder}),
                        );
                    }
                    ui.close();
                }
            };
            chrome::menu(&options).show(&mut menu);
            chrome::context_menu(&row).show(menu);
        });
    }

    fn scene_view_row(&mut self, ui: &mut Ui, view: &SavedView, depth: usize) {
        ui.push_id(("scene", &view.id), |ui| {
            let selected = self.current_view.as_ref() == Some(&view.id);
            let thumbnail = self.scene_browser.thumbnails;
            let height = if thumbnail { 67.0 } else { 32.0 };
            let (_, rect) = ui.allocate_space(Vec2::new(ui.available_width(), height));
            let row = ui.interact(rect, ui.id().with("scene-row"), if self.busy { Sense::click() } else { Sense::click_and_drag() });
            row.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &view.name));
            chrome::reveal_on_focus(ui, &row);
            if !self.busy && !self.scene_read_only() {
                row.dnd_set_drag_payload(SceneDrag::View(view.id.clone()));
                self.scene_view_drop(ui, &row, rect, view);
            }
            let offset = depth.min(6) as f32 * 11.0;
            let text_area = if thumbnail {
                let width = 112.0_f32.min((rect.width() - offset) * 0.41);
                let image_area = Rect::from_center_size(
                    rect.left_center() + Vec2::new(offset + width * 0.5, 0.0),
                    Vec2::new(width, width * 9.0 / 16.0),
                );
                ui.painter().rect_filled(image_area, 0.0, chrome::colors(ui).panel);
                ui.painter().rect_stroke(image_area, 0.0, Stroke::new(1.0_f32, chrome::colors(ui).line), egui::StrokeKind::Inside);
                if view.camera.is_some() {
                    self.scene_thumbnail(ui, image_area.shrink(1.0), &view.id);
                }
                Rect::from_min_max(
                    egui::pos2(image_area.right() + 10.0, rect.center().y - 17.0),
                    egui::pos2(rect.right(), rect.center().y + 17.0),
                )
            } else {
                rect
            };
            chrome::paint_control(ui, &row, text_area, selected);
            if !thumbnail
                && let Some(image) = self.icons.image("tree-scene", 17.0)
            {
                image.paint_at(ui, Rect::from_center_size(
                    rect.left_center() + Vec2::new(offset + 14.0, 0.0),
                    Vec2::splat(17.0),
                ));
            }
            let read_only = self.scene_read_only();
            let actions = inspector::row_control(text_area, 0);
            let label = if read_only { text_area } else { text_area.with_max_x(actions.left()) };
            inspector::row_text(ui, label, &view.name, if thumbnail { 11.0 } else { offset + 29.0 }, chrome::colors(ui).ink);
            let row = row.on_hover_text(&view.name);
            if read_only {
                return;
            }
            let options = self.row_icon(ui, actions, "panel_options",
                self.t("Scene Actions", "场景操作"), !self.busy);
            if !self.busy && row.clicked() {
                self.scene_browser.chosen_folder = None;
                self.show_scene(ui.ctx(), &view.id);
            }
            let mut menu = |ui: &mut Ui| {
                if ui.button(self.t("Update from Current View", "从当前视图更新")).clicked() {
                    self.edit(ui.ctx(), json!({"op":"scene_update", "id":view.id, "camera":self.viewport.camera_pose()}));
                    ui.close();
                }
                if ui.button(self.t("Rename…", "重命名…")).clicked() {
                    self.name_dialog(NameTarget::Scene(view.id.clone()), view.name.clone());
                    ui.close();
                }
                let siblings: Vec<_> = self.views.iter().filter(|peer| peer.folder == view.folder)
                    .map(|peer| peer.id.clone()).collect();
                if let Some(index) = siblings.iter().position(|id| id == &view.id) {
                    for (enabled, before, label) in [
                        (index > 0, siblings.get(index.saturating_sub(1)), self.t("Move Up", "上移")),
                        (index + 1 < siblings.len(), siblings.get(index + 2), self.t("Move Down", "下移")),
                    ] {
                        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
                            self.scene_drop(ui, &SceneDrag::View(view.id.clone()), view.folder.as_deref(), before.map(String::as_str));
                            ui.close();
                        }
                    }
                }
                self.scene_move_menu(ui, &SceneDrag::View(view.id.clone()));
                self.composition_menu(ui);
                if ui.button(self.t("Delete Scene", "删除场景")).clicked() {
                    if self.is_native(){
                        #[cfg(not(target_arch="wasm32"))]
                        self.confirm_scene_removal(&view.name,Some(&view.id));
                    } else {
                        self.edit(ui.ctx(), json!({"op":"scene_delete", "id":view.id}));
                    }
                    ui.close();
                }
            };
            chrome::menu(&options).show(&mut menu);
            chrome::context_menu(&row).show(menu);
        });
    }

    fn can_move_scene_row(
        &self,
        drag: &SceneDrag,
        parent: Option<&str>,
        before: Option<&str>,
    ) -> bool {
        if self.busy {
            return false;
        }
        match drag {
            SceneDrag::Folder(folder) => {
                if self.scene_browser.parent(folder) == parent {
                    return false;
                }
                let mut ancestor = parent;
                while let Some(name) = ancestor {
                    if name == folder {
                        return false;
                    }
                    ancestor = self.scene_browser.parent(name);
                }
                true
            }
            SceneDrag::View(id) => {
                let Some(index) = self.views.iter().position(|view| &view.id == id) else {
                    return false;
                };
                before != Some(id.as_str())
                    && (self.views[index].folder.as_deref() != parent
                        || self.views[index + 1..]
                            .iter()
                            .find(|view| view.folder.as_deref() == parent)
                            .map(|view| view.id.as_str())
                            != before)
            }
        }
    }

    fn scene_folder_drop(
        &mut self,
        ui: &Ui,
        row: &egui::Response,
        rect: Rect,
        parent: Option<&str>,
    ) {
        if let Some(drag) = row.dnd_hover_payload::<SceneDrag>()
            && self.can_move_scene_row(&drag, parent, None)
        {
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(2.0_f32, chrome::colors(ui).marker),
                egui::StrokeKind::Inside,
            );
            if row.dnd_release_payload::<SceneDrag>().is_some() {
                self.scene_drop(ui, &drag, parent, None);
            }
        }
    }

    fn scene_view_drop(&mut self, ui: &Ui, row: &egui::Response, rect: Rect, target: &SavedView) {
        let (Some(drag), Some(pointer)) = (
            row.dnd_hover_payload::<SceneDrag>(),
            ui.ctx().pointer_hover_pos(),
        ) else {
            return;
        };
        let SceneDrag::View(id) = drag.as_ref() else {
            return;
        };
        let below = pointer.y >= rect.center().y;
        if &target.id == id {
            return;
        }
        let before = if below {
            self.views
                .iter()
                .skip_while(|view| view.id != target.id)
                .skip(1)
                .find(|view| view.folder == target.folder && &view.id != id)
                .map(|view| view.id.clone())
        } else {
            Some(target.id.clone())
        };
        let parent = target.folder.as_deref();
        if self.can_move_scene_row(&drag, parent, before.as_deref()) {
            ui.painter().hline(
                rect.x_range(),
                if below { rect.bottom() } else { rect.top() },
                Stroke::new(2.0_f32, chrome::colors(ui).marker),
            );
            if row.dnd_release_payload::<SceneDrag>().is_some() {
                self.scene_drop(ui, &drag, parent, before.as_deref());
            }
        }
    }

    fn scene_move_menu(&mut self, ui: &mut Ui, drag: &SceneDrag) {
        ui.menu_button(self.t("Move to Folder", "移入文件夹"), |ui| {
            let folders: Vec<_> = std::iter::once(None)
                .chain(
                    self.scene_browser
                        .folders
                        .iter()
                        .map(|folder| Some(folder.name.clone())),
                )
                .collect();
            for parent in &folders {
                let name = parent.as_deref().unwrap_or(self.t("Top Level", "顶层"));
                let allowed = self.can_move_scene_row(drag, parent.as_deref(), None);
                if ui.add_enabled(allowed, egui::Button::new(name)).clicked() {
                    self.scene_drop(ui, drag, parent.as_deref(), None);
                    ui.close();
                }
            }
        });
    }

    fn scene_drop(
        &mut self,
        ui: &Ui,
        drag: &SceneDrag,
        parent: Option<&str>,
        before: Option<&str>,
    ) {
        if let Some(parent) = parent {
            self.scene_browser.collapsed.remove(parent);
        }
        let command = match drag {
            SceneDrag::Folder(folder) => {
                json!({"op":"scene_tree_move", "folder":folder, "parent":parent})
            }
            SceneDrag::View(id) => {
                json!({"op":"scene_tree_move", "id":id, "parent":parent, "before":before})
            }
        };
        self.edit(ui.ctx(), command);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_search_reads_nested_rows_in_qt_order_and_opens_matching_ancestors() {
        let folder = |name: &str, parent: Option<&str>| SceneFolder {
            name: name.into(),
            parent: parent.map(String::from),
        };
        let view = |name: &str, folder: Option<&str>| SavedView {
            id: name.into(),
            name: name.into(),
            folder: folder.map(String::from),
            camera: None,
            style: None,
            #[cfg(windows)]
            photo: None,
        };
        let rows = |browser: &SceneBrowser, views: &[SavedView]| {
            browser
                .rows(views)
                .into_iter()
                .map(|row| match row {
                    SceneRow::Folder(name, depth) => (name, depth),
                    SceneRow::View(view, depth) => (view.name, depth),
                })
                .collect::<Vec<_>>()
        };
        let mut browser = SceneBrowser::default();
        browser.update(
            vec![
                folder("Deliverables", None),
                folder("Plans", Some("Deliverables")),
            ],
            true,
        );
        let views = [
            view("Overview", None),
            view("Ground Floor", Some("Plans")),
            view("West Elevation", Some("Deliverables")),
        ];
        assert_eq!(
            rows(&browser, &views),
            [
                ("Deliverables".into(), 0),
                ("Plans".into(), 1),
                ("Ground Floor".into(), 2),
                ("West Elevation".into(), 1),
                ("Overview".into(), 0),
            ]
        );
        browser.collapsed.insert("Deliverables".into());
        assert_eq!(
            rows(&browser, &views),
            [("Deliverables".into(), 0), ("Overview".into(), 0)]
        );
        browser.search = " FLOOR ".into();
        assert_eq!(
            rows(&browser, &views),
            [
                ("Deliverables".into(), 0),
                ("Plans".into(), 1),
                ("Ground Floor".into(), 2),
            ]
        );
        browser.search = "unmatched".into();
        assert!(rows(&browser, &views).is_empty());

        // A matching ancestor also opens a previously folded subfolder.
        browser.collapsed.insert("Plans".into());
        browser.search = "Deliverables".into();
        assert!(rows(&browser, &views).contains(&("Ground Floor".into(), 2)));
        browser.search = "  ".into();
        assert_eq!(
            rows(&browser, &views),
            [("Deliverables".into(), 0), ("Overview".into(), 0)]
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scene_search_disclosure_keeps_folds_and_destination_until_a_real_row_click() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.panel = Panel::Scenes;
        app.document_name = "Courtyard.fm".into();
        app.scene_browser.update(
            vec![
                SceneFolder {
                    name: "Deliverables".into(),
                    parent: None,
                },
                SceneFolder {
                    name: "Plans".into(),
                    parent: Some("Deliverables".into()),
                },
            ],
            true,
        );
        app.scene_browser.choose_folder("Plans");
        app.scene_browser.collapsed.insert("Deliverables".into());
        app.scene_browser.search = "plan".into();
        let frame = |app: &mut Workbench, events| {
            ctx.run(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(265., 620.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new())
                        .show(ctx, |ui| {
                            app.scene_browser_panel(ui);
                        });
                },
            )
        };
        let click = |app: &mut Workbench, pos| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            frame(app, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(app, vec![button(false)]);
        };
        let drawn = frame(&mut app, vec![]);
        let label = |name: &str| {
            drawn.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(text) if text.galley.text() == name => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
        };
        let folder = label("Deliverables").unwrap();
        let arrow = egui::pos2(11., folder.y);
        click(&mut app, arrow);
        assert!(app.scene_browser.collapsed.contains("Deliverables"));
        assert_eq!(app.scene_destination().as_deref(), Some("Plans"));
        click(&mut app, folder);
        assert_eq!(app.scene_destination().as_deref(), Some("Deliverables"));
        assert!(label("Courtyard.fm").is_none());
        click(&mut app, label("Courtyard").unwrap());
        assert_eq!(app.scene_destination(), None);
        app.scene_browser.search.clear();
        frame(&mut app, vec![]);
        click(&mut app, arrow);
        assert!(!app.scene_browser.collapsed.contains("Deliverables"));
    }
}
