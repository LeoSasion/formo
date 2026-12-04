use eframe::egui::{self, Context, Key, KeyboardShortcut, Modifiers, Ui};
use serde_json::json;

use super::{DocumentAction, Gesture, Tool, Update, Workbench};
use crate::{
    chrome,
    viewport::{CubeFace, View},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    Structure,
    Layers,
    Scenes,
    Display,
    Styles,
    Components,
    Annotations,
    #[cfg(not(target_arch = "wasm32"))]
    Bim,
    #[cfg(not(target_arch = "wasm32"))]
    Terrain,
    #[cfg(windows)]
    PhotoMatch,
}

impl Panel {
    pub(super) const ALL: [Self; 4] = [Self::Structure, Self::Layers, Self::Scenes, Self::Display];

    pub(super) fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Structure => ("Structure", "结构"),
            Self::Layers => ("Layers", "图层"),
            Self::Scenes => ("Scenes", "场景"),
            Self::Display => ("Display", "显示"),
            Self::Styles => ("Style Library", "样式库"),
            Self::Components => ("Components", "组件"),
            Self::Annotations => ("Section & Annotations", "截面与标注"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Bim => ("BIM & Quantities", "BIM 与量表"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Terrain => ("Terrain", "地形"),
            #[cfg(windows)]
            Self::PhotoMatch => ("Photo Match", "照片匹配"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Structure => "panel_browser",
            Self::Layers => "layers_panel",
            Self::Scenes => "scenes_list",
            Self::Display | Self::Styles => "styles",
            Self::Components => "model",
            Self::Annotations => "section",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Bim => "model",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Terrain => "terrain_grid",
            #[cfg(windows)]
            Self::PhotoMatch => "photo_match",
        }
    }
}

#[derive(Clone)]
pub(super) enum NameTarget {
    Object(String),
    NewLayer,
    Layer(String),
    NewScene,
    Scene(String),
}

impl NameTarget {
    fn title(&self) -> (&'static str, &'static str) {
        match self {
            Self::Object(_) => ("Rename Object", "重命名对象"),
            Self::NewLayer => ("New Layer", "新建图层"),
            Self::Layer(_) => ("Rename Layer", "重命名图层"),
            Self::NewScene => ("New Scene", "新建场景"),
            Self::Scene(_) => ("Rename Scene", "重命名场景"),
        }
    }
}

pub(super) enum Dialog {
    Name {
        target: NameTarget,
        text: String,
        focus: bool,
    },
    AssignLayer(Vec<String>),
    Shortcuts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    New,
    Open,
    ImportObj,
    ImportDxf,
    Save,
    SaveAs,
    Demo,
    Close,
    CloseProject,
    RecoverProjects,
    DocumentUnits,
    Preferences,
    MaterialLibrary,
    StyleLibrary,
    SheetComposer,
    #[cfg(not(target_arch = "wasm32"))]
    Extensions,
    #[cfg(not(target_arch = "wasm32"))]
    TerrainProfile,
    Section,
    Dimension,
    TextLabel,
    Present,
    CopyPath,
    ExportImage,
    ExportModel,
    ExportVideo,
    Undo,
    Redo,
    Copy,
    Paste,
    SelectAll,
    SelectNone,
    Delete,
    MakeGroup,
    Explode,
    EnterGroup,
    LeaveGroup,
    Rename,
    AssignLayer,
    Hide,
    Show,
    Lock,
    Unlock,
    Standard(CubeFace),
    Perspective,
    Parallel,
    CameraSettings,
    LockView,
    ExpandView,
    FitModel,
    FitSelection,
    Tool(Tool),
    ShowPanel(Panel),
    TogglePanel,
    FindObject,
    NewLayer,
    NewScene,
    Search,
    Shortcuts,
}

use Action::*;

const FILE: &[Action] = &[
    New,
    Open,
    ImportObj,
    ImportDxf,
    Save,
    SaveAs,
    CloseProject,
    RecoverProjects,
    Demo,
    CopyPath,
    ExportImage,
    ExportModel,
    ExportVideo,
    Close,
];
const EDIT: &[Action] = &[
    Undo,
    Redo,
    Copy,
    Paste,
    SelectAll,
    SelectNone,
    Delete,
    MakeGroup,
    Explode,
    EnterGroup,
    LeaveGroup,
    Rename,
    AssignLayer,
    Hide,
    Show,
    Lock,
    Unlock,
];
const CAMERA: &[Action] = &[
    Perspective,
    Parallel,
    CameraSettings,
    LockView,
    ExpandView,
    Tool(super::Tool::Zoom),
    Tool(super::Tool::ZoomWindow),
    Tool(super::Tool::Orbit),
    Tool(super::Tool::Pan),
    FitModel,
    FitSelection,
];
const DRAW: &[Action] = &[
    Tool(super::Tool::Line),
    Tool(super::Tool::Rectangle),
    Tool(super::Tool::Circle),
    Tool(super::Tool::Polygon),
    Tool(super::Tool::Arc),
    Section,
    Dimension,
    TextLabel,
];
const TOOLS: &[Action] = &[
    Tool(super::Tool::Select),
    Tool(super::Tool::Extrude),
    Tool(super::Tool::Move),
    Tool(super::Tool::Rotate),
    Tool(super::Tool::Scale),
    Tool(super::Tool::Offset),
    Tool(super::Tool::Bevel),
    Tool(super::Tool::Erase),
    Tool(super::Tool::Paint),
    Tool(super::Tool::Tape),
    Tool(super::Tool::GuidePoint),
];
const WINDOW: &[Action] = &[
    Present,
    ShowPanel(Panel::Structure),
    ShowPanel(Panel::Layers),
    ShowPanel(Panel::Scenes),
    ShowPanel(Panel::Display),
    ShowPanel(Panel::Components),
    ShowPanel(Panel::Annotations),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::Bim),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::Terrain),
    #[cfg(not(target_arch = "wasm32"))]
    TerrainProfile,
    #[cfg(windows)]
    ShowPanel(Panel::PhotoMatch),
    #[cfg(not(target_arch = "wasm32"))]
    Extensions,
    TogglePanel,
    FindObject,
    NewLayer,
    NewScene,
    DocumentUnits,
    Preferences,
    MaterialLibrary,
    StyleLibrary,
    SheetComposer,
];
const HELP: &[Action] = &[Search, Shortcuts];
const CONTEXT: &[Action] = &[
    EnterGroup,
    LeaveGroup,
    MakeGroup,
    Explode,
    AssignLayer,
    Hide,
    Lock,
    Rename,
    Copy,
    Paste,
    Delete,
    FitSelection,
];

impl Action {
    pub(super) fn label(self, app: &Workbench) -> &'static str {
        let (en, zh) = match self {
            New => ("New", "新建"),
            Open => ("Open IGZ…", "打开 IGZ…"),
            ImportObj => ("Import OBJ…", "导入 OBJ…"),
            ImportDxf => ("Import DXF…", "导入 DXF…"),
            Save if cfg!(target_arch = "wasm32") => ("Download IGZ", "下载 IGZ"),
            Save => ("Save", "保存"),
            SaveAs => ("Save As…", "另存为…"),
            Demo => ("Open Sample", "打开示例"),
            Close => ("Close Window", "关闭窗口"),
            CloseProject => ("Close Current Project", "关闭当前项目"),
            RecoverProjects => ("Recover Unsaved Projects…", "恢复未保存的项目…"),
            DocumentUnits => ("Document Units…", "文档单位…"),
            Preferences => ("Preferences…", "偏好设置…"),
            MaterialLibrary => ("Material Library…", "材质库…"),
            StyleLibrary => ("Style Library…", "样式库…"),
            SheetComposer => ("Sheet Composer", "图纸编排"),
            #[cfg(not(target_arch = "wasm32"))]
            Extensions => ("Extension Manager", "扩展管理"),
            #[cfg(not(target_arch = "wasm32"))]
            TerrainProfile => ("Draw Terrain Profile", "绘制地形纵断面"),
            Section => ("Place Section Plane", "放置截面"),
            Dimension => ("Place Dimension", "添加尺寸标注"),
            TextLabel => ("Place Text Label", "添加文字标注"),
            Present => ("Presentation", "演示"),
            CopyPath => ("Copy Saved File Path", "复制已保存文件路径"),
            ExportImage => ("Export Image…", "导出图像…"),
            ExportModel => ("Export 3D Model…", "导出 3D 模型…"),
            ExportVideo => ("Export Scene Video…", "导出场景视频…"),
            Undo => ("Undo", "撤销"),
            Redo => ("Redo", "重做"),
            Copy => ("Copy", "复制"),
            Paste => ("Paste", "粘贴"),
            SelectAll => ("Select All", "全选"),
            SelectNone => ("Deselect All", "取消全选"),
            Delete if app.sheets_active() => ("Delete Sheet Object", "删除图纸对象"),
            Delete => ("Delete Selection", "删除选区"),
            MakeGroup => ("Make Group", "建组"),
            Explode => ("Explode Group", "炸开组"),
            EnterGroup => ("Enter Group", "进入组"),
            LeaveGroup => ("Exit Group", "退出组"),
            Rename => ("Rename Object…", "重命名对象…"),
            AssignLayer => ("Move to Layer…", "移入图层…"),
            Hide => ("Hide Selection", "隐藏选区"),
            Show => ("Show Object", "显示对象"),
            Lock => ("Lock Group", "锁定组"),
            Unlock => ("Unlock Group", "解锁组"),
            Standard(side) => {
                let (_, en, zh, _) = side.properties();
                (en, zh)
            }
            Perspective => ("Perspective Projection", "透视投影"),
            Parallel => ("Parallel Projection", "平行投影"),
            CameraSettings => ("Camera Settings…", "相机设置…"),
            LockView if app.viewport.locked => ("Unlock View", "解锁视口"),
            LockView => ("Lock View", "锁定视口"),
            ExpandView if app.view_expanded() => ("Restore View Layout", "还原视口布局"),
            ExpandView => ("Expand Active View", "放大活动视口"),
            FitModel => ("Zoom to Model", "缩放至模型"),
            FitSelection => ("Zoom to Selection", "缩放至选区"),
            Tool(tool) => return tool.label(app.chinese),
            ShowPanel(panel) => match panel {
                Panel::Structure => ("Structure Panel", "结构面板"),
                Panel::Layers => ("Layers Panel", "图层面板"),
                Panel::Scenes => ("Scenes Panel", "场景面板"),
                Panel::Display => ("Display Panel", "显示面板"),
                Panel::Styles => Panel::Styles.label(),
                Panel::Components => ("Component Library", "组件库"),
                Panel::Annotations => ("Section & Annotations", "截面与标注"),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::Bim => Panel::Bim.label(),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::Terrain => Panel::Terrain.label(),
                #[cfg(windows)]
                Panel::PhotoMatch => Panel::PhotoMatch.label(),
            },
            TogglePanel => ("Toggle Right Panel", "显示或隐藏右栏"),
            FindObject => ("Find an Object", "查找对象"),
            NewLayer => ("New Layer…", "新建图层…"),
            NewScene => ("New Scene…", "新建场景…"),
            Search => ("Search Commands…", "搜索命令…"),
            Shortcuts => ("Keyboard Shortcuts", "快捷键表"),
        };
        app.t(en, zh)
    }

    fn supported(self) -> bool {
        !(cfg!(target_arch = "wasm32")
            && matches!(
                self,
                SaveAs | Close | CloseProject | RecoverProjects | CopyPath | ExportVideo
            ))
    }

    pub(super) fn default_shortcut(self) -> Option<KeyboardShortcut> {
        let (modifiers, key) = match self {
            New => (Modifiers::COMMAND, Key::N),
            Open => (Modifiers::COMMAND, Key::O),
            Preferences => (Modifiers::COMMAND, Key::Comma),
            Save => (Modifiers::COMMAND, Key::S),
            SaveAs => (Modifiers::COMMAND | Modifiers::SHIFT, Key::S),
            CloseProject => (Modifiers::COMMAND, Key::W),
            Dimension => (Modifiers::NONE, Key::D),
            TextLabel => (Modifiers::NONE, Key::X),
            Undo => (Modifiers::COMMAND, Key::Z),
            Redo => (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            Copy => (Modifiers::COMMAND, Key::C),
            Paste => (Modifiers::COMMAND, Key::V),
            SelectAll => (Modifiers::COMMAND, Key::A),
            Delete => (Modifiers::NONE, Key::Delete),
            MakeGroup => (Modifiers::NONE, Key::G),
            Explode => (Modifiers::COMMAND | Modifiers::SHIFT, Key::G),
            EnterGroup => (Modifiers::COMMAND, Key::Enter),
            FitModel => (Modifiers::NONE, Key::F2),
            ExpandView => (Modifiers::CTRL, Key::Space),
            Search => (Modifiers::NONE, Key::F3),
            Tool(tool) => (Modifiers::NONE, tool.shortcut_key()?),
            _ => return None,
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }

    pub(super) fn category(self, app: &Workbench) -> &'static str {
        let (en, zh) = if FILE.contains(&self) {
            ("File", "文件")
        } else if EDIT.contains(&self) {
            ("Edit", "编辑")
        } else if CAMERA.contains(&self) || matches!(self, Standard(_)) {
            ("Camera", "相机")
        } else if DRAW.contains(&self) {
            ("Draw", "绘制")
        } else if TOOLS.contains(&self) {
            ("Tools", "工具")
        } else if WINDOW.contains(&self) {
            ("Window", "窗口")
        } else {
            ("Help", "帮助")
        };
        app.t(en, zh)
    }
}

pub(super) fn actions() -> impl Iterator<Item = Action> {
    HELP.iter()
        .chain(FILE)
        .chain(EDIT)
        .chain(CAMERA)
        .chain(DRAW)
        .chain(TOOLS)
        .chain(WINDOW)
        .copied()
        .chain(CubeFace::ALL.into_iter().map(Standard))
        .filter(|action| action.supported())
}

impl Workbench {
    fn focused_object(&self) -> Option<&crate::api::Object> {
        self.focused_object
            .as_ref()
            .and_then(|id| self.objects.iter().find(|obj| &obj.id == id))
    }

    pub(super) fn enabled(&self, action: Action, _ctx: &Context) -> bool {
        if !action.supported() {
            return false;
        }
        if action == Preferences {
            return !self.busy;
        }
        if matches!(
            action,
            ShowPanel(_) | TogglePanel | FindObject | Search | Shortcuts
        ) {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            action,
            New | Open | Demo | Close | RecoverProjects | Extensions
        ) {
            return !self.busy;
        }
        if self.busy || self.session.is_none() {
            return false;
        }
        if self.sheets_active() {
            return match action {
                Delete => self.sheet_item_deletable(),
                Undo => self.can_undo,
                Redo => self.can_redo,
                New | Open | Save | SaveAs | Demo | Close | CloseProject | RecoverProjects
                | CopyPath | SheetComposer => true,
                _ => false,
            };
        }
        let group = |id: &String| {
            self.objects
                .iter()
                .any(|obj| &obj.id == id && obj.kind == "group")
        };
        let groups = || !self.selected.is_empty() && self.selected.iter().all(group);
        match action {
            ExpandView => self.has_multiple_views(),
            Standard(_) | Perspective | Parallel | CameraSettings | FitModel | FitSelection
                if self.viewport.locked =>
            {
                false
            }
            CopyPath => self.document_path.is_some(),
            Present => self.viewport.has_rect() && !self.sheets_active(),
            ExportImage | ExportModel => !self.delivery.busy && self.viewport.has_rect(),
            ExportVideo => {
                self.delivery.video_available && !self.delivery.busy && self.views.len() > 1
            }
            Undo => self.can_undo || matches!(self.gesture, Gesture::Line(_)),
            Redo => self.can_redo,
            Paste => self.can_paste,
            Copy | Delete | Hide | FitSelection => !self.selected.is_empty(),
            SelectAll => {
                self.objects.iter().any(|obj| obj.editable) || !self.editable_edges.is_empty()
            }
            SelectNone => !self.selected.is_empty() || self.focused_object.is_some(),
            EnterGroup | Rename => self.selected.len() == 1 && group(&self.selected[0]),
            LeaveGroup => !self.edit_path.is_empty(),
            MakeGroup => {
                self.can_group
                    && !self.selected.is_empty()
                    && !(self.selected.len() == 1 && group(&self.selected[0]))
            }
            Explode => self.can_group && groups(),
            Lock => groups(),
            Show => self.focused_object().is_some_and(|obj| obj.hidden),
            Unlock => self.focused_object().is_some_and(|obj| obj.locked),
            AssignLayer => !self.selected.is_empty() && !self.layers.is_empty(),
            NewScene => self.viewport.has_rect(),
            _ => true,
        }
    }

    pub(super) fn run(&mut self, ctx: &Context, action: Action) {
        if !self.enabled(action, ctx) {
            return;
        }
        match action {
            New => self.request_document_action(ctx, DocumentAction::New),
            Open => self.request_document_action(ctx, DocumentAction::Open),
            ImportObj => self.choose_import(ctx, super::imports::Format::Obj),
            ImportDxf => self.choose_import(ctx, super::imports::Format::Dxf),
            Demo => self.request_document_action(ctx, DocumentAction::Demo),
            Close => self.request_document_action(ctx, DocumentAction::Close),
            CloseProject => {
                #[cfg(not(target_arch = "wasm32"))]
                self.request_document_action(ctx, DocumentAction::CloseProject);
            }
            RecoverProjects => {
                #[cfg(not(target_arch = "wasm32"))]
                self.open_recoveries();
            }
            DocumentUnits => self.open_units(ctx),
            Preferences => self.open_import_preferences(ctx),
            MaterialLibrary => self.open_materials(ctx),
            StyleLibrary => self.open_styles(ctx),
            SheetComposer => self.open_sheets(),
            #[cfg(not(target_arch = "wasm32"))]
            Extensions => self.open_extensions(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            TerrainProfile => self.start_terrain_profile(ctx),
            Section => self.start_annotation(super::annotations::AnnotationTool::Section, ctx),
            Dimension => self.start_annotation(super::annotations::AnnotationTool::Dimension, ctx),
            TextLabel => self.start_annotation(super::annotations::AnnotationTool::Text, ctx),
            Present => self.begin_presentation(ctx),
            CopyPath => {
                if let Some(path) = &self.document_path {
                    ctx.copy_text(path.to_string_lossy().into_owned());
                }
            }
            ExportImage => self.open_delivery(super::ExportKind::Image),
            ExportModel => self.open_delivery(super::ExportKind::Model),
            ExportVideo => self.open_delivery(super::ExportKind::Video),
            Save | SaveAs => {
                self.save_as = action == SaveAs;
                self.save(ctx);
            }
            Undo => self.undo(ctx),
            Redo => self.edit_gesture(ctx, json!({"op":"redo"}), Gesture::Idle),
            Copy => self.command(
                ctx,
                json!({"op":"copy", "ids":self.selected}),
                Update::Clipboard,
            ),
            Paste => {
                self.set_tool(super::Tool::Select);
                self.paste_pending = true;
            }
            SelectAll => {
                self.focused_object = None;
                self.selected = self
                    .objects
                    .iter()
                    .filter(|obj| obj.editable)
                    .map(|obj| obj.id.clone())
                    .chain(self.editable_edges.iter().cloned())
                    .collect();
            }
            SelectNone => self.select([], Modifiers::NONE),
            Delete if self.sheets_active() => self.remove_sheet_item(ctx),
            Delete | MakeGroup | Explode | Hide | Lock => {
                let op = match action {
                    Delete => "delete",
                    MakeGroup => "make_group",
                    Explode => "explode",
                    Hide => "object_hide",
                    _ => "object_lock",
                };
                self.edit(ctx, json!({"op":op, "ids":self.selected}));
            }
            Show | Unlock => {
                let op = if action == Show {
                    "object_show"
                } else {
                    "object_unlock"
                };
                self.edit(ctx, json!({"op":op, "id":self.focused_object}));
            }
            EnterGroup => self.edit_group(ctx, self.selected.first().cloned()),
            LeaveGroup => self.edit_group(ctx, None),
            Rename => {
                if let Some(obj) = self
                    .objects
                    .iter()
                    .find(|obj| self.selected.contains(&obj.id))
                {
                    self.name_dialog(NameTarget::Object(obj.id.clone()), obj.name.clone());
                }
            }
            AssignLayer => self.dialog = Some(Dialog::AssignLayer(self.selected.clone())),
            Standard(side) => self.viewport.set_view(View::Standard(side)),
            Perspective | Parallel => self.viewport.set_projection(action == Perspective),
            CameraSettings => self.open_camera_settings(),
            LockView => {
                self.viewport.locked = !self.viewport.locked;
                self.viewport.cancel_navigation();
                self.set_dirty(true);
            }
            ExpandView => self.expand_active_view(),
            FitModel => self.viewport.fit(),
            FitSelection => self.viewport.fit_selection(&self.selected),
            Tool(tool) => self.set_tool(tool),
            ShowPanel(panel) => {
                self.panel = panel;
                if !self.inspector_visible(ctx) {
                    self.inspector_open = Some(true);
                }
                #[cfg(windows)]
                if panel == Panel::PhotoMatch {
                    self.open_photo_match(ctx);
                }
            }
            TogglePanel => self.inspector_open = Some(!self.inspector_visible(ctx)),
            FindObject => {
                self.run(ctx, ShowPanel(Panel::Structure));
                self.focus_outliner = true;
            }
            NewLayer => self.name_dialog(NameTarget::NewLayer, self.unique_layer_name()),
            NewScene => self.name_dialog(NameTarget::NewScene, self.unique_scene_name()),
            Search => {
                self.tools_open = !self.tools_open;
                if self.tools_open {
                    self.command_search.clear();
                    self.focus_commands = true;
                    egui::Popup::close_all(ctx);
                }
            }
            Shortcuts => {
                self.shortcuts.open();
                self.dialog = Some(Dialog::Shortcuts);
            }
        }
    }

    fn unique_layer_name(&self) -> String {
        let label = self.t("Layer", "图层");
        (1..)
            .map(|n| format!("{label} {n}"))
            .find(|name| !self.layers.iter().any(|layer| &layer.name == name))
            .unwrap()
    }

    fn unique_scene_name(&self) -> String {
        let label = self.t("Scene", "场景");
        (1..)
            .map(|n| format!("{label} {n}"))
            .find(|name| !self.views.iter().any(|view| &view.name == name))
            .unwrap()
    }

    pub(super) fn menu_item(&mut self, ui: &mut Ui, action: Action) {
        if !action.supported() {
            return;
        }
        let checked = match action {
            LockView => self.viewport.locked,
            Perspective => self.viewport.perspective(),
            Parallel => !self.viewport.perspective(),
            ShowPanel(panel) => self.panel == panel && self.inspector_visible(ui.ctx()),
            StyleLibrary => self.panel == Panel::Styles && self.inspector_visible(ui.ctx()),
            Tool(tool) => tool == self.tool,
            _ => false,
        };
        let shortcut = self.shortcuts.label(action, ui.ctx());
        let enabled = self.enabled(action, ui.ctx());
        if chrome::menu_row(ui, action.label(self), &shortcut, checked, enabled).clicked() {
            ui.close();
            self.run(ui.ctx(), action);
        }
    }

    pub(super) fn main_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(216.0);
        for ((en, zh), group) in [
            (("File", "文件"), FILE),
            (("Edit", "编辑"), EDIT),
            (("Camera", "相机"), CAMERA),
            (("Draw", "绘制"), DRAW),
            (("Tools", "工具"), TOOLS),
            (("Window", "窗口"), WINDOW),
            (("Help", "帮助"), HELP),
        ] {
            ui.menu_button(self.t(en, zh), |ui| {
                ui.set_min_width(220.0);
                if group == CAMERA {
                    ui.menu_button(self.t("Standard Views", "标准视图"), |ui| {
                        for side in CubeFace::ALL {
                            self.menu_item(ui, Standard(side));
                        }
                    });
                    ui.separator();
                }
                for &action in group {
                    self.menu_item(ui, action);
                }
            });
        }
    }

    pub(super) fn viewport_menu(&mut self, response: &egui::Response, target: Option<String>) {
        if response.secondary_clicked() && !self.busy && !self.tools_open && self.dialog.is_none() {
            if target.as_ref().is_none_or(|id| !self.selected.contains(id)) {
                self.select(target, Modifiers::NONE);
            }
            self.group_click = None;
        }
        if self.tools_open
            || self.dialog.is_some()
            || self.confirm.is_some()
            || self.document_modal()
        {
            return;
        }
        chrome::context_menu(response).show(|ui| {
            ui.set_min_width(204.0);
            if self.selected.is_empty() {
                if !self.edit_path.is_empty() {
                    self.menu_item(ui, LeaveGroup);
                }
                self.menu_item(ui, Paste);
                self.menu_item(ui, SelectAll);
                self.menu_item(ui, FitModel);
            } else {
                for &action in CONTEXT {
                    if (action != LeaveGroup || !self.edit_path.is_empty())
                        && (!matches!(action, EnterGroup | Explode | Lock | Rename)
                            || self.enabled(action, ui.ctx()))
                    {
                        self.menu_item(ui, action);
                    }
                }
            }
        });
    }

    pub(super) fn search_commands(&mut self, ctx: &Context) {
        if !self.tools_open {
            return;
        }
        let mut picked = None;
        let result = chrome::modal(ctx, "command search", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 490.0));
            chrome::dialog_title(ui, self.t("Search Commands", "搜索命令"));
            let hint = self.t("Type a command name or shortcut…", "输入命令名称或快捷键…");
            let search = ui.add(chrome::dialog_input(
                egui::TextEdit::singleline(&mut self.command_search).hint_text(hint),
            ));
            if std::mem::take(&mut self.focus_commands) {
                search.request_focus();
            }
            let query = self.command_search.trim().to_lowercase();
            let candidates = actions()
                .filter(|a| *a != Search)
                .filter_map(|action| {
                    let label = action.label(self);
                    let shortcut = self.shortcuts.label(action, ctx);
                    let matches = query.split_whitespace().all(|term| {
                        label.to_lowercase().contains(term)
                            || shortcut.to_lowercase().contains(term)
                    });
                    matches.then_some((action, label, shortcut))
                })
                .collect::<Vec<_>>();
            let activate = (search.has_focus() || search.lost_focus())
                && ctx.input(|input| input.key_pressed(Key::Enter));
            if activate {
                picked = candidates
                    .iter()
                    .map(|(action, _, _)| *action)
                    .find(|a| self.enabled(*a, ctx));
            }
            let list_height =
                chrome::menu_list_height((ctx.content_rect().height() * 0.45).min(390.0));
            if candidates.is_empty() {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), list_height),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.colored_label(
                            chrome::MUTED,
                            self.t("No matching commands.", "没有匹配的命令。"),
                        );
                    },
                );
                return;
            }
            egui::ScrollArea::vertical()
                .min_scrolled_height(list_height)
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    chrome::menu_style(ui.style_mut());
                    for (action, label, shortcut) in candidates {
                        if chrome::menu_row(ui, label, &shortcut, false, self.enabled(action, ctx))
                            .clicked()
                        {
                            picked = Some(action);
                        }
                    }
                });
        });
        if result.should_close() || picked.is_some() {
            self.tools_open = false;
        }
        if let Some(action) = picked {
            self.run(ctx, action);
        }
    }

    pub(super) fn name_dialog(&mut self, target: NameTarget, text: String) {
        self.dialog = Some(Dialog::Name {
            target,
            text,
            focus: true,
        });
    }

    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut finished = false;
        let result = chrome::modal(ctx, "workbench action", |ui| match &mut dialog {
            Dialog::Name {
                target,
                text,
                focus,
            } => {
                ui.set_width(chrome::dialog_width(ctx, 368.0));
                let (en, zh) = target.title();
                chrome::dialog_title(ui, self.t(en, zh));
                let editor = ui.add(chrome::dialog_input(
                    egui::TextEdit::singleline(text).char_limit(240),
                ));
                let just_opened = std::mem::take(focus);
                if just_opened {
                    editor.request_focus();
                    if let Some(mut state) = egui::TextEdit::load_state(ctx, editor.id) {
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(text.chars().count()),
                            )));
                        state.store(ctx, editor.id);
                    }
                }
                let name = text.trim();
                let valid = !name.is_empty()
                    && match target {
                        NameTarget::Layer(_) | NameTarget::NewLayer => {
                            !self.layers.iter().any(|ly| ly.name == name)
                        }
                        NameTarget::Scene(_) | NameTarget::NewScene => {
                            !self.views.iter().any(|view| view.name == name)
                        }
                        NameTarget::Object(_) => true,
                    };
                let enter = !just_opened
                    && (editor.has_focus() || editor.lost_focus())
                    && ctx.input(|i| i.key_pressed(Key::Enter));
                chrome::dialog_actions(ui, |ui| {
                    if ui
                        .add_enabled(valid, chrome::dialog_primary(self.t("Confirm", "确认")))
                        .clicked()
                        || valid && enter
                    {
                        let command = match target {
                            NameTarget::Object(id) => {
                                json!({"op":"object_rename", "id":id, "name":name})
                            }
                            NameTarget::NewLayer => json!({"op":"layer_add", "name":name}),
                            NameTarget::Layer(layer) => {
                                json!({"op":"layer_rename", "layer":layer, "name":name})
                            }
                            NameTarget::NewScene => {
                                json!({"op":"scene_add", "name":name, "camera":self.viewport.camera_pose()})
                            }
                            NameTarget::Scene(id) => {
                                json!({"op":"scene_rename", "id":id, "name":name})
                            }
                        };
                        self.edit(ctx, command);
                        finished = true;
                    }
                    finished |= ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            }
            Dialog::AssignLayer(ids) => {
                ui.set_width(chrome::dialog_width(ctx, 368.0));
                chrome::dialog_title(ui, self.t("Move to Layer", "移入图层"));
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        chrome::menu_style(ui.style_mut());
                        for layer in &self.layers {
                            if chrome::menu_row(ui, &layer.name, "", false, true).clicked() {
                                let command =
                                    json!({"op":"object_layer", "ids":ids, "layer":layer.name});
                                self.edit(ctx, command);
                                finished = true;
                                break;
                            }
                        }
                    });
                chrome::dialog_footer(ui, |ui| {
                    finished |= ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            }
            Dialog::Shortcuts => self.shortcut_editor(ui, &mut finished),
        });
        if !finished && !result.should_close() {
            self.dialog = Some(dialog);
        }
    }

    pub(super) fn show_scene(&mut self, ctx: &Context, id: &str) {
        if !self.try_animate_scene(ctx, id) {
            self.command(ctx, json!({"op":"scene_show", "id":id}), Update::SceneShown);
        }
    }
}
