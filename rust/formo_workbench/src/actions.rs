use eframe::egui::{self, Context, Key, KeyboardShortcut, Modifiers, Ui};
use serde_json::json;

use super::{DocumentAction, Gesture, Tool, Update, Workbench, batch_rename::BatchRename};
use super::solid_tools::Operation as SolidOperation;
#[cfg(not(target_arch = "wasm32"))]
use super::walkthrough::Mode as WalkMode;
#[cfg(not(target_arch = "wasm32"))]
#[path = "layer_removal.rs"]
mod layer_removal;
use crate::{
    api::SaveMode,
    chrome,
    viewport::{CubeFace, ModelAxis, View},
};

// Neither target can be selected normally. Keep the right-click independent
// of both the selection and outliner focus.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
enum DirectAction {
    UnlockGroup(String),
    ShowEdge(usize),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct DirectPick {
    session: String,
    document: String,
    revision: String,
    path: Vec<String>,
    id: String,
    action: DirectAction,
    point: egui::Pos2,
    rect: egui::Rect,
    slot: usize,
    camera: crate::viewport::HomeCamera,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Panel {
    #[default]
    Structure,
    Layers,
    Scenes,
    Display,
    Styles,
    Components,
    Parts,
    Annotations,
    Drawing,
    #[cfg(not(target_arch = "wasm32"))]
    Blender,
    #[cfg(not(target_arch = "wasm32"))]
    Bim,
    #[cfg(not(target_arch = "wasm32"))]
    Terrain,
    #[cfg(not(target_arch = "wasm32"))]
    SolidInspector,
    #[cfg(not(target_arch = "wasm32"))]
    AiAssistant,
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
            Self::Parts => ("Parts", "零件"),
            Self::Annotations => ("Section & Annotations", "剖面与标注"),
            Self::Drawing => ("Drawing and Snapping", "绘制与捕捉"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Blender => ("Blender Render", "Blender 渲染"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Bim => ("BIM & Quantities", "BIM 与量表"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::Terrain => ("Terrain", "地形"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::SolidInspector => ("Solid Inspector", "实体诊断"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::AiAssistant => ("AI Assistant", "AI 助手"),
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
            Self::Parts => "solid_split",
            Self::Annotations => "section",
            Self::Drawing => "line",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Blender => "panel_render",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Bim => "model",
            #[cfg(not(target_arch = "wasm32"))]
            Self::Terrain => "terrain_grid",
            #[cfg(not(target_arch = "wasm32"))]
            Self::SolidInspector => "model",
            #[cfg(not(target_arch = "wasm32"))]
            Self::AiAssistant => "search",
            #[cfg(windows)]
            Self::PhotoMatch => "photo_match",
        }
    }
}

#[derive(Clone)]
pub(super) struct RowTargets {
    ids: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    project_rows: crate::native::ReviewedRows,
    #[cfg(not(target_arch = "wasm32"))]
    pictures: Vec<super::reference_image::SelectedReference>,
    #[cfg(not(target_arch = "wasm32"))]
    plane: Option<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    parts: Option<std::sync::Arc<crate::viewport::PartSelection>>,
    hidden: Vec<String>,
    session: Option<String>,
    revision: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    parent: Vec<String>,
}

impl RowTargets {
    pub(super) fn capture(app: &Workbench) -> Self {
        Self {
            ids: app.selected.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            project_rows: app.selected_project_rows(),
            #[cfg(not(target_arch = "wasm32"))]
            pictures: app.reference_selection().to_vec(),
            #[cfg(not(target_arch = "wasm32"))]
            plane: app.annotations.selected_plane,
            #[cfg(not(target_arch = "wasm32"))]
            parts: app.part_selection.clone().filter(|p| p.partial()),
            hidden: app.hidden_selection.clone(),
            session: app.session.clone(),
            revision: app.modeling.revision().map(str::to_owned),
            #[cfg(not(target_arch = "wasm32"))]
            parent: app.python_console.edit_ids.clone(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn same_project_rows(&self, app: &Workbench) -> bool {
        self.project_rows.guides.iter().eq(app.selected_guides.keys())
            && self.project_rows.dimensions == app.annotations.selected_dimensions
            && self.project_rows.labels == app.annotations.selected_labels
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn same_parts(&self, app: &Workbench) -> bool {
        match (&self.parts, app.part_selection.as_ref().filter(|p| p.partial())) {
            (None, None) => true,
            (Some(before), Some(now)) => std::sync::Arc::ptr_eq(before, now)
                || before.split_owners().1 == now.split_owners().1,
            _ => false,
        }
    }

    // The replacement chooser allows reselecting the exact same rows in
    // another owner order. A different edge on the same mesh is a new pick.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn same_members(&self, app: &Workbench) -> bool {
        self.session == app.session
            && self.revision.as_deref() == app.modeling.revision()
            && self.parent == app.python_console.edit_ids
            && self.hidden == app.hidden_selection
            && self.same_project_rows(app)
            && self.same_parts(app)
            && self.ids.len() == app.selected.len()
            && (self.ids == app.selected || {
                let ids = crate::app::id_membership(self.ids.iter(), self.ids.len());
                app.selected.iter().all(ids)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn same_drawing_selection(&self, app: &Workbench) -> bool {
        self.ids == app.selected
            && self.plane == app.annotations.selected_plane
            && self.pictures.as_slice() == app.reference_selection()
            && self.parent.len() == app.edit_path.len()
            && self.same_members(app)
    }

    pub(super) fn current(&self, app: &Workbench, ctx: &Context, action: Action) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.parent != app.python_console.edit_ids
            || action == Action::MakeComponent && self.parent.len() != app.edit_path.len()
            || action == Action::AssignLayer
                && (self.plane != app.annotations.selected_plane || !self.same_parts(app)
                    || self.pictures.as_slice() != app.reference_selection())
            || matches!(action, Action::AssignLayer | Action::MakeComponent | Action::Tool(super::Tool::Rotate))
                && !self.same_project_rows(app)
        {
            return false;
        }
        self.ids == app.selected
            && self.hidden == app.hidden_selection
            && self.session == app.session
            && self.revision.as_deref() == app.modeling.revision()
            && app.enabled(action, ctx)
    }
}

#[derive(Clone)]
pub(super) enum NameTarget {
    NewAssignedLayer(RowTargets),
    Object(RowTargets),
    Component(RowTargets),
    #[cfg(not(target_arch = "wasm32"))]
    PictureComponent(Vec<super::reference_image::SelectedReference>),
    #[cfg(not(target_arch = "wasm32"))]
    LocalComponent {
        rows: RowTargets,
        from_owners: bool,
        part: std::sync::Arc<crate::viewport::PartSelection>,
    },
    NewLayer,
    Layer(String),
    NewScene(Option<String>),
    Scene(String),
    NewSceneFolder(Option<String>),
    SceneFolder(String),
}

impl NameTarget {
    fn title(&self) -> (&'static str, &'static str) {
        match self {
            Self::Object(_) => ("Rename Object", "重命名对象"),
            Self::Component(_) => ("Make Component", "制作组件"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::PictureComponent(_) | Self::LocalComponent { .. } => ("Make Component", "制作组件"),
            Self::NewLayer => ("New Layer", "新建图层"),
            Self::NewAssignedLayer(_) => ("New Layer for Selection", "新建图层并移入选区"),
            Self::Layer(_) => ("Rename Layer", "重命名图层"),
            Self::NewScene(_) => ("New Scene", "新建场景"),
            Self::Scene(_) => ("Rename Scene", "重命名场景"),
            Self::NewSceneFolder(_) => ("New Scene Folder", "新建场景文件夹"),
            Self::SceneFolder(_) => ("Rename Scene Folder", "重命名场景文件夹"),
        }
    }
}

pub(super) enum Dialog {
    #[cfg(not(target_arch = "wasm32"))]
    InsertModel(super::projects::ModelInsert),
    #[cfg(not(target_arch = "wasm32"))]
    ScaleFigure(Box<super::scale_figure::Gallery>),
    #[cfg(not(target_arch = "wasm32"))]
    ReviewReference(Vec<super::reference_image::SelectedReference>, super::reference_image::Decision),
    #[cfg(not(target_arch = "wasm32"))]
    ReferenceProperty {
        field: super::reference_image::Property,
        pick: super::reference_image::SelectedReference,
        text: String,
        focus: bool,
    },
    Name {
        target: NameTarget,
        text: String,
        focus: bool,
    },
    AssignLayer(RowTargets),
    #[cfg(not(target_arch = "wasm32"))]
    RemoveLayer {
        session: String,
        document: String,
        base: String,
        name: String,
        into: Option<String>,
        merge: bool,
        redo: bool,
        armed: bool,
    },
    #[cfg(not(target_arch = "wasm32"))]
    RemoveLayerFolder {
        session: String,
        base: String,
        name: String,
    },
    #[cfg(not(target_arch = "wasm32"))]
    RemoveScene {
        session: String,
        base: String,
        name: String,
        id: Option<String>,
    },
    #[cfg(not(target_arch = "wasm32"))]
    Remove(super::native_removal::Confirmation),
    #[cfg(not(target_arch = "wasm32"))]
    RemoveGuides(super::native_removal::GuideConfirmation),
    #[cfg(not(target_arch = "wasm32"))]
    ReplaceArray(Box<super::native_removal::ArrayConfirmation>),
    #[cfg(not(target_arch = "wasm32"))]
    ReplaceSolids(Box<super::solid_tools::Confirmation>),
    BatchRename((RowTargets, BatchRename)),
    #[cfg(not(target_arch = "wasm32"))]
    Rail(super::tool_rail::Editor),
    Shortcuts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SelectionExpansion {
    Connected,
    BoundingEdges,
    Material,
    Layer,
    Definition,
}

impl SelectionExpansion {
    fn command(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::BoundingEdges => "bounds",
            Self::Material => "material",
            Self::Layer => "layer",
            Self::Definition => "definition",
        }
    }

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Connected => ("Select All Connected", "选择所有相连实体"),
            Self::BoundingEdges => ("Select Bounding Edges", "选择轮廓边"),
            Self::Material => ("Select Same Material", "选择同材质实体"),
            Self::Layer => ("Select Same Layer", "选择同图层实体"),
            Self::Definition => ("Select All Instances", "选择同定义实例"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    New,
    Open,
    ImportObj,
    ImportDxf,
    ImportStl,
    ImportGlb,
    ImportImage,
    #[cfg(not(target_arch = "wasm32"))]
    ImportFaceMe,
    #[cfg(not(target_arch = "wasm32"))]
    InsertFigure,
    #[cfg(not(target_arch = "wasm32"))]
    InsertModel,
    Save,
    SaveAs,
    Demo,
    Close,
    CloseProject,
    RecoverProjects,
    DocumentUnits,
    Preferences,
    #[cfg(windows)]
    SpaceMouse,
    MaterialLibrary,
    ModelInfo,
    #[cfg(not(target_arch = "wasm32"))]
    LocalMcp,
    #[cfg(not(target_arch = "wasm32"))]
    ModelRecipe,
    #[cfg(not(target_arch = "wasm32"))]
    PythonConsole,
    TexturePosition,
    StyleLibrary,
    SheetComposer,
    #[cfg(not(target_arch = "wasm32"))]
    Extensions,
    #[cfg(not(target_arch = "wasm32"))]
    TerrainProfile,
    #[cfg(not(target_arch = "wasm32"))]
    SiteLocation,
    #[cfg(not(target_arch = "wasm32"))]
    BimDelivery,
    #[cfg(not(target_arch = "wasm32"))]
    Workspaces,
    North,
    #[cfg(not(target_arch = "wasm32"))]
    GeoPath,
    Section,
    SectionBox,
    ToggleSectionBox,
    Dimension,
    TextLabel,
    NewSolidText,
    EditSolidText,
    Present,
    CopyPath,
    ExportImage,
    ExportViewSvg,
    ExportViewDxf,
    ExportModel,
    ExportVideo,
    Undo,
    Redo,
    RepeatLast,
    Cut,
    Copy,
    Paste,
    PasteInPlace,
    SelectAll,
    InvertSelection,
    JoinSegments,
    SelectNone,
    ExpandSelection(SelectionExpansion),
    Delete,
    MakeGroup,
    MakeComponent,
    MakeUnique,
    ReplaceComponent,
    SplitComponent,
    Explode,
    EnterGroup,
    LeaveGroup,
    Rename,
    RenameSelection,
    AssignLayer,
    Hide,
    Show,
    UnhideLast,
    UnhideAll,
    Lock,
    Unlock,
    ReverseFaces,
    OrientFaces,
    SoftenEdges,
    HardenEdges,
    Standard(CubeFace),
    Isometric,
    ToggleProjection,
    Perspective,
    TwoPoint,
    Parallel,
    CameraSettings,
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode),
    LockView,
    ExpandView,
    FitModel,
    FitSelection,
    #[cfg(not(target_arch = "wasm32"))]
    AlignFace,
    PreciseScale,
    MoveElement,
    FillLoops,
    FlipAlong(ModelAxis),
    FollowMe,
    SolidTools,
    Solid(SolidOperation),
    Tool(Tool),
    ShowPanel(Panel),
    TogglePanel,
    FindObject,
    NewLayer,
    NewScene,
    Search,
    Shortcuts,
    #[cfg(not(target_arch = "wasm32"))]
    CustomizeRail,
    About,
    Documentation,
    ReleaseNotes,
}

use Action::*;

const FILE: &[Action] = &[
    New,
    Open,
    ImportObj,
    ImportDxf,
    ImportStl,
    ImportGlb,
    ImportImage,
    #[cfg(not(target_arch = "wasm32"))]
    ImportFaceMe,
    #[cfg(not(target_arch = "wasm32"))]
    InsertFigure,
    #[cfg(not(target_arch = "wasm32"))]
    InsertModel,
    Save,
    SaveAs,
    CloseProject,
    RecoverProjects,
    Demo,
    CopyPath,
    ExportImage,
    ExportViewSvg,
    ExportViewDxf,
    ExportModel,
    ExportVideo,
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::Blender),
    Close,
];
const EDIT: &[Action] = &[
    Undo,
    Redo,
    RepeatLast,
    Cut,
    Copy,
    Paste,
    PasteInPlace,
    SelectAll,
    InvertSelection,
    JoinSegments,
    SelectNone,
    RenameSelection,
    Delete,
    MakeGroup,
    MakeComponent,
    MakeUnique,
    ReplaceComponent,
    Explode,
    EnterGroup,
    LeaveGroup,
    Rename,
    AssignLayer,
    Hide,
    Show,
    UnhideLast,
    UnhideAll,
    Lock,
    Unlock,
    ReverseFaces,
    OrientFaces,
    SoftenEdges,
    HardenEdges,
];
const SELECTION_EXPANSIONS: &[Action] = &[
    ExpandSelection(SelectionExpansion::Connected),
    ExpandSelection(SelectionExpansion::BoundingEdges),
    ExpandSelection(SelectionExpansion::Material),
    ExpandSelection(SelectionExpansion::Layer),
    ExpandSelection(SelectionExpansion::Definition),
];
const CAMERA: &[Action] = &[
    ToggleProjection,
    Perspective,
    TwoPoint,
    Parallel,
    CameraSettings,
    ToggleSectionBox,
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode::Position),
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode::Walk),
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode::Look),
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode::FirstPerson),
    LockView,
    ExpandView,
    Tool(super::Tool::Zoom),
    Tool(super::Tool::ZoomWindow),
    Tool(super::Tool::Orbit),
    Tool(super::Tool::Pan),
    FitModel,
    FitSelection,
    #[cfg(not(target_arch = "wasm32"))]
    AlignFace,
];
const DRAW: &[Action] = &[
    Tool(super::Tool::Line),
    Tool(super::Tool::Freehand),
    Tool(super::Tool::Rectangle),
    Tool(super::Tool::RotatedRectangle),
    Tool(super::Tool::Circle),
    Tool(super::Tool::GuideCircle),
    Tool(super::Tool::Polygon),
    Tool(super::Tool::Arc),
    Tool(super::Tool::TwoPointArc),
    Tool(super::Tool::CenterArc),
    Tool(super::Tool::Pie),
    Section,
    SectionBox,
    Dimension,
    TextLabel,
    NewSolidText,
    EditSolidText,
];
const TOOLS: &[Action] = &[
    Tool(super::Tool::Select),
    Tool(super::Tool::Extrude),
    Tool(super::Tool::Move),
    MoveElement,
    FillLoops,
    Tool(super::Tool::Rotate),
    Tool(super::Tool::Scale),
    PreciseScale,
    Tool(super::Tool::Flip),
    FlipAlong(ModelAxis::X),
    FlipAlong(ModelAxis::Y),
    FlipAlong(ModelAxis::Z),
    SolidTools,
    Solid(SolidOperation::OuterShell),
    Solid(SolidOperation::Union),
    Solid(SolidOperation::Subtract),
    Solid(SolidOperation::Trim),
    Solid(SolidOperation::Intersect),
    Solid(SolidOperation::Split),
    SplitComponent,
    FollowMe,
    Tool(super::Tool::Offset),
    Tool(super::Tool::Bevel),
    Tool(super::Tool::Erase),
    Tool(super::Tool::Paint),
    TexturePosition,
    Tool(super::Tool::Tape),
    Tool(super::Tool::GuidePoint),
    Tool(super::Tool::Protractor),
    North,
    #[cfg(not(target_arch = "wasm32"))]
    GeoPath,
    Tool(super::Tool::ChangeAxes),
];
const WINDOW: &[Action] = &[
    #[cfg(not(target_arch = "wasm32"))]
    CustomizeRail,
    Present,
    ShowPanel(Panel::Structure),
    ShowPanel(Panel::Layers),
    ShowPanel(Panel::Scenes),
    ShowPanel(Panel::Display),
    ShowPanel(Panel::Components),
    ShowPanel(Panel::Parts),
    ShowPanel(Panel::Annotations),
    ShowPanel(Panel::Drawing),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::Bim),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::Terrain),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::SolidInspector),
    #[cfg(not(target_arch = "wasm32"))]
    ShowPanel(Panel::AiAssistant),
    #[cfg(not(target_arch = "wasm32"))]
    TerrainProfile,
    #[cfg(not(target_arch = "wasm32"))]
    SiteLocation,
    #[cfg(not(target_arch = "wasm32"))]
    BimDelivery,
    #[cfg(not(target_arch = "wasm32"))]
    Workspaces,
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
    #[cfg(windows)]
    SpaceMouse,
    MaterialLibrary,
    ModelInfo,
    #[cfg(not(target_arch = "wasm32"))]
    LocalMcp,
    #[cfg(not(target_arch = "wasm32"))]
    ModelRecipe,
    #[cfg(not(target_arch = "wasm32"))]
    PythonConsole,
    StyleLibrary,
    SheetComposer,
];
const HELP: &[Action] = &[Search, Shortcuts, Documentation, ReleaseNotes, About];
const CONTEXT: &[Action] = &[
    EnterGroup,
    LeaveGroup,
    MakeGroup,
    MakeComponent,
    MakeUnique,
    ReplaceComponent,
    SplitComponent,
    Explode,
    AssignLayer,
    Hide,
    Lock,
    Rename,
    PreciseScale,
    Tool(super::Tool::ChangeAxes),
    RenameSelection,
    EditSolidText,
    #[cfg(not(target_arch = "wasm32"))]
    AlignFace,
    ReverseFaces,
    OrientFaces,
    SoftenEdges,
    HardenEdges,
    Cut,
    Copy,
    Paste,
    PasteInPlace,
    SelectNone,
    JoinSegments,
    Delete,
    FitSelection,
];

impl Action {
    pub(super) fn label(self, app: &Workbench) -> &'static str {
        let (en, zh) = self.labels(app);
        app.t(en, zh)
    }

    // Keep earlier toolbar names discoverable in both search surfaces. The
    // persisted action and its shortcut stay the same.
    pub(super) fn search_aliases(self) -> &'static str {
        match self {
            Tool(super::Tool::Extrude) => "extrude 拉伸 pushpull",
            ShowPanel(Panel::Annotations) => "截面与标注",
            _ => "",
        }
    }

    pub(super) fn labels(self, app: &Workbench) -> (&'static str, &'static str) {
        match self {
            New => ("New", "新建"),
            Open => ("Open Project…", "打开工程…"),
            ImportObj => ("Import OBJ…", "导入 OBJ…"),
            ImportDxf => ("Import DXF…", "导入 DXF…"),
            ImportStl => ("Import STL…", "导入 STL…"),
            ImportGlb => ("Import GLB…", "导入 GLB…"),
            #[cfg(not(target_arch = "wasm32"))]
            InsertModel => ("Insert Model…", "插入模型…"),
            #[cfg(not(target_arch = "wasm32"))]
            InsertFigure => ("Insert Scale Figure…", "插入比例人物…"),
            #[cfg(not(target_arch = "wasm32"))]
            ImportFaceMe => ("Import Face-Me Image…", "导入始终朝向相机的图片…"),
            ImportImage => ("Import Reference Image…", "导入参考图片…"),
            Save if cfg!(target_arch = "wasm32") => ("Download .fm", "下载 .fm"),
            Save => ("Save", "保存"),
            SaveAs => ("Save As…", "另存为…"),
            Demo => ("Open Sample", "打开示例"),
            Close => ("Close Window", "关闭窗口"),
            CloseProject => ("Close Current Project", "关闭当前项目"),
            RecoverProjects => ("Recover Unsaved Projects…", "恢复未保存的项目…"),
            DocumentUnits => ("Document Units…", "文档单位…"),
            Preferences => ("Preferences…", "偏好设置…"),
            #[cfg(windows)]
            SpaceMouse => ("3D Mouse (SpaceMouse)…", "3D 鼠标…"),
            MaterialLibrary => ("Material Library…", "材质库…"),
            ModelInfo => ("Model Info…", "模型信息…"),
            #[cfg(not(target_arch = "wasm32"))]
            LocalMcp => ("Local MCP Connection…", "MCP 本机连接…"),
            #[cfg(not(target_arch = "wasm32"))]
            ModelRecipe => ("Model Recipe…", "建模配方…"),
            #[cfg(not(target_arch = "wasm32"))]
            PythonConsole => ("Python Console…", "Python 控制台…"),
            TexturePosition => ("Position Texture…", "纹理定位…"),
            StyleLibrary => ("Style Library…", "样式库…"),
            SheetComposer => ("Sheets", "图纸"),
            #[cfg(not(target_arch = "wasm32"))]
            Extensions => ("Extension Manager", "扩展管理"),
            #[cfg(not(target_arch = "wasm32"))]
            TerrainProfile => ("Draw Terrain Profile", "绘制地形纵断面"),
            #[cfg(not(target_arch = "wasm32"))]
            SiteLocation => ("Project Location…", "项目位置…"),
            #[cfg(not(target_arch = "wasm32"))]
            BimDelivery => ("Project & Delivery…", "项目与交付…"),
            #[cfg(not(target_arch = "wasm32"))]
            Workspaces => ("Workspace…", "工作区…"),
            Section => ("Place Section Plane", "放置截面"),
            North => ("Set North", "定北"),
            #[cfg(not(target_arch = "wasm32"))]
            GeoPath => ("Trace Geographic Path", "绘制地理路径"),
            SectionBox => ("New Section Box", "新建剖切盒"),
            ToggleSectionBox => ("Toggle Section Box", "切换剖切盒"),
            Dimension => ("Place Dimension", "添加尺寸标注"),
            TextLabel => ("Place Text Label", "添加文字标注"),
            NewSolidText => ("3D Text…", "立体文字…"),
            EditSolidText if app.is_native() && !app.edit_path.is_empty() =>
                ("Exit Group and Edit 3D Text…", "退出组并编辑立体文字…"),
            EditSolidText => ("Edit 3D Text…", "编辑立体文字…"),
            Present => ("Presentation", "演示"),
            CopyPath => ("Copy Saved File Path", "复制已保存文件路径"),
            ExportImage => ("Export Image…", "导出图像…"),
            ExportViewSvg => ("Export View as SVG…", "导出视图为 SVG…"),
            ExportViewDxf => ("Export View as DXF…", "导出视图为 DXF…"),
            ExportModel => ("Export 3D Model…", "导出 3D 模型…"),
            ExportVideo if app.is_native() => ("Export Scene Animation…", "导出场景动画…"),
            ExportVideo => ("Export Scene Video…", "导出场景视频…"),
            Undo => ("Undo", "撤销"),
            Redo => ("Redo", "重做"),
            RepeatLast => ("Repeat Last Command", "重复上次命令"),
            Cut => ("Cut", "剪切"),
            Copy => ("Copy", "复制"),
            Paste => ("Paste", "粘贴"),
            PasteInPlace => ("Paste in Place", "原位粘贴"),
            SelectAll => ("Select All", "全选"),
            InvertSelection => ("Invert Selection", "反选"),
            JoinSegments => ("Join Segments…", "合并线段…"),
            SelectNone => ("Deselect All", "取消全选"),
            ExpandSelection(expansion) => expansion.label(),
            Delete if app.sheets_active() => ("Delete Sheet Object", "删除图纸对象"),
            Delete => ("Delete Selection", "删除选区"),
            MakeGroup => ("Make Group", "建组"),
            MakeComponent => ("Make Component…", "制作组件…"),
            MakeUnique => ("Make Unique", "独立化组件"),
            ReplaceComponent => ("Replace Component…", "替换组件…"),
            SplitComponent => ("Split into Parts", "拆为零件"),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if app.reference_selection().len() > 1 => ("Explode Images…", "炸开多张图片…"),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if app.current_reference().is_some() => ("Explode Image", "炸开图片"),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if app.is_native() && app.multiple_closed_owners() => ("Explode Groups", "炸开多个组"),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if app.is_native() && app.selected_container().is_some_and(|row| row.component) => ("Explode Component", "炸开组件"),
            Explode => ("Explode Group", "炸开组"),
            EnterGroup
                if app.is_native()
                    && app.enter_group_target().is_some_and(|id| {
                        app.outliner_groups.iter().any(|g| g.component && g.id == id)
                    }) =>
            {
                ("Edit Component", "编辑组件")
            }
            LeaveGroup if app.edit_instances.is_some() => ("Exit Component", "退出组件"),
            EnterGroup => ("Enter Group", "进入组"),
            LeaveGroup => ("Exit Group", "退出组"),
            Rename => ("Rename Object…", "重命名对象…"),
            RenameSelection => ("Rename Selection…", "批量改名…"),
            AssignLayer => ("Move to Layer…", "移入图层…"),
            Hide => ("Hide Selection", "隐藏选区"),
            Show => ("Show Object", "显示对象"),
            UnhideLast => ("Unhide Last", "显示上次隐藏的内容"),
            UnhideAll => ("Unhide All", "全部取消隐藏"),
            #[cfg(not(target_arch = "wasm32"))]
            Lock if app.reference_selection().len() > 1 => ("Lock images", "锁定所选图片"),
            #[cfg(not(target_arch = "wasm32"))]
            Lock if app.current_reference().is_some() => ("Lock image", "锁定图片"),
            Lock => ("Lock Group", "锁定组"),
            Unlock => ("Unlock Group", "解锁组"),
            ReverseFaces => ("Reverse Faces", "反转面"),
            OrientFaces => ("Orient Faces", "统一面方向"),
            SoftenEdges => ("Soften Edges", "柔化边线"),
            HardenEdges => ("Harden Edges", "硬化边线"),
            Standard(side) => {
                let (_, en, zh, _) = side.properties();
                (en, zh)
            }
            Isometric => ("Isometric", "等轴测"),
            ToggleProjection => ("Toggle Perspective / Parallel", "切换透视与平行投影"),
            Perspective => ("Three-point perspective", "三点透视"),
            TwoPoint => ("Two-point perspective", "两点透视"),
            Parallel => ("Parallel Projection", "平行投影"),
            CameraSettings => ("Camera Settings…", "相机设置…"),
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(mode) => mode.label(),
            LockView if app.viewport.locked => ("Unlock View", "解锁视口"),
            LockView => ("Lock View", "锁定视口"),
            ExpandView if app.view_expanded() => ("Restore View Layout", "还原视口布局"),
            ExpandView => ("Expand Active View", "放大活动视口"),
            FitModel => ("Zoom to Model", "缩放至模型"),
            FitSelection => ("Zoom to Selection", "缩放至选区"),
            #[cfg(not(target_arch = "wasm32"))]
            AlignFace => ("Align View", "对齐视图"),
            MoveElement => ("Move Vertex, Edge or Face", "联动移动点、边或面"),
            FillLoops => ("Form Face from Closed Edges", "闭合边线成面"),
            PreciseScale => ("Precise Scale…", "精确缩放…"),
            FollowMe => ("Follow Me", "路径跟随"),
            FlipAlong(ModelAxis::X) => ("Flip Along X", "沿 X 轴翻转"),
            FlipAlong(ModelAxis::Y) => ("Flip Along Y", "沿 Y 轴翻转"),
            FlipAlong(ModelAxis::Z) => ("Flip Along Z", "沿 Z 轴翻转"),
            SolidTools => ("Solid Tools", "实体工具"),
            Solid(operation) => operation.label(),
            Tool(tool) => (tool.label(false), tool.label(true)),
            ShowPanel(panel) => match panel {
                Panel::Structure => ("Structure Panel", "结构面板"),
                Panel::Layers => ("Layers Panel", "图层面板"),
                Panel::Scenes => ("Scenes Panel", "场景面板"),
                Panel::Display => ("Display Panel", "显示面板"),
                Panel::Styles => Panel::Styles.label(),
                Panel::Components => ("Component Library", "组件库"),
                Panel::Parts => ("Parts Panel", "零件面板"),
                Panel::Annotations | Panel::Drawing => panel.label(),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::Blender => ("Render with Blender…", "使用 Blender 渲染…"),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::Bim => Panel::Bim.label(),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::Terrain => Panel::Terrain.label(),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::SolidInspector => Panel::SolidInspector.label(),
                #[cfg(not(target_arch = "wasm32"))]
                Panel::AiAssistant => Panel::AiAssistant.label(),
                #[cfg(windows)]
                Panel::PhotoMatch => Panel::PhotoMatch.label(),
            },
            TogglePanel => ("Toggle Right Panel", "显示或隐藏右栏"),
            FindObject => ("Find an Object", "查找对象"),
            NewLayer => ("New Layer…", "新建图层…"),
            NewScene => ("New Scene…", "新建场景…"),
            Search => ("Search Commands…", "搜索命令…"),
            #[cfg(not(target_arch = "wasm32"))]
            CustomizeRail => ("Customize Toolbar…", "自定义工具栏…"),
            Shortcuts => ("Keyboard Shortcuts", "快捷键表"),
            About => ("About FORMO…", "关于 FORMO…"),
            Documentation => ("Documentation", "文档"),
            ReleaseNotes => ("Release Notes", "更新说明"),
        }
    }

    fn supported(self) -> bool {
        !(cfg!(target_arch = "wasm32")
            && matches!(
                self,
                SaveAs | Close | CloseProject | RecoverProjects | CopyPath | ExportVideo | ImportStl | ImportGlb
            ))
    }

    fn menu_gap(self) -> f32 {
        match self {
            ImportImage | Save | Close | Cut | SelectAll | RenameSelection
            | Tool(super::Tool::Circle | super::Tool::Arc | super::Tool::Rotate
                | super::Tool::Flip | super::Tool::Offset)
            | Section | SolidTools | ShowPanel(Panel::Structure) | TogglePanel | DocumentUnits
            | About => 14.,
            _ => 0.,
        }
    }

    pub(super) fn visible(self, app: &Workbench) -> bool {
        // The independent host cannot present service-only commands as
        // available. Menus, keyboard shortcuts and search share this gate.
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self, CustomizeRail | ImportFaceMe | InsertFigure | InsertModel | AlignFace) {
            return app.is_native();
        }
        if matches!(
            self,
            MoveElement
                | ToggleSectionBox
                | FillLoops
                | ReverseFaces
                | OrientFaces
                | UnhideLast
                | UnhideAll
                | Tool(super::Tool::GuideCircle)
        ) {
            return app.is_native();
        }
        if app.is_native() {
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(
                self,
                ModelRecipe
                    | ImportImage
                    | Cut
                    | Copy
                    | Paste
                    | PasteInPlace
                    | ShowPanel(Panel::Terrain)
                    | TerrainProfile
                    | GeoPath
                    | SiteLocation
                    | TexturePosition
                    | Walkthrough(_)
                    | SoftenEdges
                    | HardenEdges
                    | FollowMe
                    | SolidTools
                    | Solid(_)
            ) {
                return true;
            }
            if self == ExportVideo {
                return cfg!(any(debug_assertions, feature = "qa-benchmark", test));
            }
            use super::Tool as T;
            return matches!(self,
                New | Open | Save | SaveAs | Demo | Close | CloseProject | RecoverProjects
                | CopyPath | Undo | Redo | RepeatLast | SelectAll | InvertSelection | SelectNone | Dimension
                | ExpandSelection(_) | North | Section | SectionBox | TextLabel | NewSolidText | EditSolidText
                | EnterGroup | LeaveGroup | MakeGroup | Explode | MakeComponent | MakeUnique | ReplaceComponent | SplitComponent | Rename | RenameSelection | AssignLayer | Delete | FlipAlong(_)
                | Hide | Show | Lock | Unlock | Standard(_) | Isometric | ToggleProjection
                | Perspective | TwoPoint | Parallel | LockView | ExpandView | FitModel | FitSelection
                | CameraSettings | DocumentUnits | Preferences | TogglePanel | FindObject | NewLayer | NewScene | Present | MaterialLibrary | StyleLibrary | Search | Shortcuts | About | PreciseScale
                | ShowPanel(Panel::Structure | Panel::Layers | Panel::Display | Panel::Scenes | Panel::Annotations | Panel::Components | Panel::Parts)
                | Tool(T::Select | T::Line | T::Rectangle | T::RotatedRectangle | T::Circle | T::Polygon
                    | T::Bevel | T::Arc | T::TwoPointArc | T::CenterArc | T::Pie | T::Freehand | T::Extrude | T::Offset | T::Move | T::Rotate | T::Scale
                    | T::Erase | T::Paint | T::ChangeAxes | T::Tape | T::GuidePoint | T::Protractor | T::Flip | T::Orbit | T::Pan | T::Zoom | T::ZoomWindow)
            );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self, PythonConsole | ShowPanel(Panel::AiAssistant)) {
            return app.private_desktop_token().is_some();
        }
        self.supported() && (!matches!(self, SolidTools | Solid(_)) || app.solid_tools.available)
    }

    pub(super) fn default_shortcut(self) -> Option<KeyboardShortcut> {
        let (modifiers, key) = match self {
            New => (Modifiers::COMMAND, Key::N),
            Open => (Modifiers::COMMAND, Key::O),
            Preferences => (Modifiers::COMMAND, Key::Comma),
            DocumentUnits => (Modifiers::COMMAND, Key::U),
            Save => (Modifiers::COMMAND, Key::S),
            SaveAs => (Modifiers::COMMAND | Modifiers::SHIFT, Key::S),
            CloseProject => (Modifiers::COMMAND, Key::W),
            Dimension => (Modifiers::NONE, Key::D),
            North => (Modifiers::SHIFT, Key::N),
            #[cfg(not(target_arch = "wasm32"))]
            GeoPath => (Modifiers::NONE, Key::Y),
            TextLabel => (Modifiers::NONE, Key::X),
            Undo => (Modifiers::COMMAND, Key::Z),
            Redo => (Modifiers::COMMAND | Modifiers::SHIFT, Key::Z),
            RepeatLast => (Modifiers::SHIFT, Key::R),
            Cut => (Modifiers::COMMAND, Key::X),
            Copy => (Modifiers::COMMAND, Key::C),
            Paste => (Modifiers::COMMAND, Key::V),
            PasteInPlace => (Modifiers::COMMAND | Modifiers::ALT, Key::V),
            SelectAll => (Modifiers::COMMAND, Key::A),
            InvertSelection => (Modifiers::COMMAND | Modifiers::SHIFT, Key::I),
            Delete => (Modifiers::NONE, Key::Delete),
            MakeGroup => (Modifiers::COMMAND, Key::G),
            MakeComponent => (Modifiers::NONE, Key::G),
            Explode => (Modifiers::COMMAND | Modifiers::SHIFT, Key::G),
            EnterGroup => (Modifiers::COMMAND, Key::Enter),
            #[cfg(not(target_arch = "wasm32"))]
            SelectNone => (Modifiers::COMMAND, Key::T),
            #[cfg(not(target_arch = "wasm32"))]
            Hide => (Modifiers::COMMAND, Key::H),
            UnhideAll => (Modifiers::COMMAND | Modifiers::SHIFT, Key::H),
            // Leave the browser's numbered tab shortcuts alone.
            #[cfg(not(target_arch = "wasm32"))]
            Standard(face) => (Modifiers::COMMAND, match face {
                CubeFace::Top => Key::Num1,
                CubeFace::Front => Key::Num2,
                CubeFace::Right => Key::Num3,
                CubeFace::Back => Key::Num5,
                CubeFace::Left => Key::Num6,
                CubeFace::Bottom => Key::Num7,
            }),
            #[cfg(not(target_arch = "wasm32"))]
            Isometric => (Modifiers::COMMAND, Key::Num4),
            ToggleProjection => (Modifiers::SHIFT, Key::P),
            FitSelection => (Modifiers::COMMAND | Modifiers::ALT, Key::Z),
            FitModel => (Modifiers::NONE, Key::F2),
            ExpandView => (Modifiers::CTRL, Key::Space),
            Search => (Modifiers::NONE, Key::F3),
            FollowMe => (Modifiers::NONE, Key::W),
            MoveElement => (Modifiers::SHIFT, Key::M),
            FillLoops => (Modifiers::SHIFT, Key::J),
            Tool(super::Tool::Protractor) => (Modifiers::SHIFT, Key::H),
            Tool(super::Tool::CenterArc) => (Modifiers::SHIFT, Key::O),
            Tool(super::Tool::TwoPointArc) => (Modifiers::NONE, Key::A),
            Tool(super::Tool::Bevel) => (Modifiers::SHIFT, Key::F),
            Tool(tool) => (Modifiers::NONE, tool.shortcut_key()?),
            _ => return None,
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }

    pub(super) fn category(self, app: &Workbench) -> &'static str {
        let (en, zh) = if FILE.contains(&self) {
            ("File", "文件")
        } else if EDIT.contains(&self) || SELECTION_EXPANSIONS.contains(&self) {
            ("Edit", "编辑")
        } else if CAMERA.contains(&self) || matches!(self, Standard(_) | Isometric) {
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
        .chain(SELECTION_EXPANSIONS)
        .chain(CAMERA)
        .chain(DRAW)
        .chain(TOOLS)
        .chain(WINDOW)
        .copied()
        .chain([Isometric])
        .chain(CubeFace::ALL.into_iter().map(Standard))
        .filter(|action| action.supported())
}

impl Workbench {
    fn select_editable(&mut self, invert: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.edit_path.is_empty() {
            let (guides, dimensions) = self.viewport.select_guides_and_dimensions(
                invert,
                &self.selected_guides,
                &self.annotations.selected_dimensions,
            );
            self.select_editable_geometry(invert);
            self.selected_guides = guides;
            self.annotations.selected_dimensions = dimensions;
            return;
        }
        self.select_editable_geometry(invert);
    }

    fn select_editable_geometry(&mut self, invert: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && (!self.edit_path.is_empty() || self.can_unhide_all || invert && self.local_selection()) {
            let ordinary_group = !self.edit_path.is_empty() && self.edit_instances.is_none();
            let ids: Vec<_> = self
                .objects
                .iter()
                .filter(|o| o.editable)
                // A loose mesh can have an editable owner but a blocked edge
                // or face layer. Closed groups, instances and placed images
                // are selected by occurrence and need no editable mesh.
                .filter(|o| {
                    !ordinary_group
                        || o.placement.is_none()
                        || self.viewport.editable_source(std::slice::from_ref(&o.id)).is_some()
                        || self.viewport.contains_picture(&o.id)
                })
                .map(|o| o.id.clone())
                .collect();
            use crate::viewport::BoundaryPick;
            let result = self.viewport.select_rows(
                &ids,
                invert,
                &self.selected,
                self.part_selection.as_deref(),
            );
            // An unresolved group pick must never fall through to owner IDs.
            if let Some(result) = result.or_else(|| ordinary_group.then_some(BoundaryPick::Blocked)) {
                match result {
                    BoundaryPick::ClearParts => self.select([], Modifiers::NONE),
                    BoundaryPick::Selected(part) => {
                        self.begin_selection_change();
                        self.selected = part.ids();
                        self.hidden_selection.clear();
                        if part.partial() || !part.parts().any(|p| p.closed()) {
                            self.part_selection = Some(part);
                        }
                    }
                    _ => {
                        self.error = Some(
                            self.t(
                                "Check the editable geometry before selecting.",
                                "请先核对当前可编辑几何。",
                            )
                            .into(),
                        )
                    }
                }
                return;
            }
        }
        self.begin_selection_change();
        let old = std::mem::take(&mut self.selected);
        let excluded = invert.then(|| old.iter().collect::<std::collections::HashSet<_>>());
        self.selected = self
            .objects
            .iter()
            .filter(|obj| obj.editable)
            .map(|obj| &obj.id)
            .chain(&self.editable_edges)
            .filter(|id| {
                excluded
                    .as_ref()
                    .is_none_or(|excluded| !excluded.contains(id))
            })
            .cloned()
            .collect();
        self.hidden_selection.clear();
    }

    fn focused_object(&self) -> Option<&crate::api::Object> {
        self.focused_object
            .as_ref()
            .and_then(|id| self.objects.iter().find(|obj| &obj.id == id))
    }

    pub(super) fn enabled(&self, action: Action, ctx: &Context) -> bool {
        self.enabled_for(action, ctx, false)
    }

    // The padlock beside an outliner row binds the entire selected rows.
    // A partial viewport pick must never be promoted to that command.
    pub(super) fn can_lock_outliner_rows(&self, ctx: &Context) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.needs_lock_rows() || !self.reference_image.selected.is_empty()
            || self.annotations.selected_plane.is_some()
        {
            return false;
        }
        self.is_native() && !self.local_selection() && self.enabled_for(Lock, ctx, true)
    }

    fn enabled_for(&self, action: Action, _ctx: &Context, _outliner_lock: bool) -> bool {
        if !action.visible(self) {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        // After the first click a transform still owns its selection, even
        // between pointer events. Regrouping would invalidate its grip.
        if self.is_native() && matches!(action, MakeGroup | Explode)
            && (!matches!(self.gesture, Gesture::Idle) || self.transform_preview.is_some())
        {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(action, ImportFaceMe | InsertFigure | InsertModel) {
            return self.edit_path.is_empty() && self.enabled(ImportImage, _ctx);
        }
        if action == Preferences {
            return !self.busy;
        }
        #[cfg(windows)]
        if action == SpaceMouse {
            return !self.busy;
        }
        if matches!(
            action,
            ShowPanel(_) | TogglePanel | FindObject | Search | Shortcuts | About | Documentation | ReleaseNotes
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
        if action == Present {
            return self.viewport.has_rect();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Redo
            && let Some((name, into)) = &self.pending_layer_removal
            && !self.can_remove_layer(name, Some(into))
        {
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
        #[cfg(not(target_arch = "wasm32"))]
        if action == MakeGroup && self.is_native()
            && let Some(check) = self.container_group_check()
        {
            return check.is_ok();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && !self.edit_path.is_empty() {
            use super::Tool as T;
            if action == MakeComponent {
                return self.member_component_hint().is_none();
            }
            if action == MakeUnique {
                return self.member_unique_targets().is_some();
            }
            if matches!(action, Delete | Cut)
                && self.part_selection.as_ref().is_some_and(|p| {
                    p.parts()
                        .any(|p| p.closed() && !self.editable_closed_child(&p.id))
                })
            {
                return false;
            }
            if matches!(
                action,
                ReplaceComponent
                    | Show
                    | PreciseScale
                    | FlipAlong(_)
                    | Dimension
                    | Section
                    | SectionBox
                    | ToggleSectionBox
                    | TextLabel
                    | NewSolidText
                    | North
                    | NewLayer
                    | NewScene
                    | ModelRecipe
                    | ImportImage
                    | ShowPanel(Panel::Terrain)
                    | TerrainProfile
                    | GeoPath
                    | SiteLocation
                    | Tool(T::Scale | T::Flip | T::GuidePoint | T::GuideCircle)
            ) || self.edit_instances.is_some()
                && matches!(
                    action,
                    Tool(
                        T::Circle
                            | T::Polygon
                            | T::Arc
                            | T::TwoPointArc
                            | T::CenterArc
                            | T::RotatedRectangle
                            | T::Freehand
                            | T::Pie
                    )
                )
                || action == Delete
                    && !self.local_selection()
                    && !self.editable_child_selection(formo_api::MAX_REMOVALS)
                || action == Tool(T::Rotate)
                    && !(self.selected.is_empty() && self.hidden_selection.is_empty()
                        && self.selected_guides.is_empty())
                    && !self.local_selection()
                    && !self.editable_child_selection(formo_api::MAX_STEPS)
                || action == MakeGroup
                    && (self.edit_instances.is_some()
                        || !self.local_selection()
                            && !self.editable_child_selection(formo_api::MAX_GROUP_MEMBERS))
                || matches!(action, Explode | AssignLayer | Rename | RenameSelection | Lock | Unlock)
                    && self.edit_instances.is_some()
                || matches!(action, Rename | RenameSelection)
                    && (!self.hidden_selection.is_empty() || !self.selected_guides.is_empty()
                        || !self.annotations.selected_labels.is_empty()
                        || !self.annotations.selected_dimensions.is_empty()
                        || self.annotations.selected_plane.is_some())
            {
                return false;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(action, MakeGroup | MakeComponent | MakeUnique)
            && (self.has_selected_annotations() || !self.selected_guides.is_empty())
            && !self.can_retain_project_rows()
        {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Explode && self.is_native()
            && let Some(row) = self.selected_container().filter(|row| row.component)
        {
            // Never dispatch a companion image or annotation in place of the shell.
            return self.component_explode_hint(row).is_none();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Explode && self.is_native() && self.needs_ungroup_rows() {
            return self.ungroup_targets().is_some();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Lock && self.is_native() && !self.selected.is_empty() && !_outliner_lock {
            if !self.reference_image.selected.is_empty() {
                return false;
            }
            if self.needs_lock_rows() {
                return self.mixed_lock_targets().is_some();
            }
            // Ctrl+A can provide only owner IDs. Native loose meshes also
            // have kind "group", but are not closed lock targets in a mix.
            if self.selected.len() > 1 {
                let mut loose = None;
                for id in &self.selected {
                    let Some(owner) = self.layer_owner(id) else { return false };
                    let mesh = owner.placement.is_some();
                    if loose.replace(mesh).is_some_and(|was| was != mesh) {
                        return false;
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Explode && (self.has_selected_annotations() || self.geometry_and_guides()) {
            // Releasing a picture has its own command and no regroup history.
            if self.picture_to_release().is_some() {
                if self.has_selected_annotations() {
                    return false;
                }
            } else if self.local_selection() || !self.can_retain_project_rows() {
                return false;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.has_selected_annotations()
            && (action == AssignLayer && !self.is_native() || matches!(
                action,
                PreciseScale
                    | FlipAlong(_)
                    | Tool(super::Tool::Scale | super::Tool::Flip)
            ))
        {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Tool(super::Tool::Rotate) && self.has_selected_annotations()
            && (!self.is_native() || !self.hidden_selection.is_empty()
                || self.selected.is_empty() && self.selected_guides.is_empty()
                || !self.project_rows_editable())
        {
            return false;
        }
        if action == Tool(super::Tool::Rotate) && self.local_selection() {
            return self.is_native()
                && self.hidden_selection.is_empty()
                && self.part_selection.as_ref().is_some_and(|p| {
                    p.matches(&self.selected)
                        && p.parts()
                            .all(|owner| owner.has_geometry() || !owner.vertices.is_empty() || owner.closed())
                });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(action, Delete | SelectNone | MakeGroup | MakeComponent | Explode | Lock)
            && !self.reference_selection().is_empty()
            || matches!(action, Tool(super::Tool::Rotate | super::Tool::Scale)) && self.reference_selection().len() > 1
        {
            return action == SelectNone || self.reference_selection().iter().all(|p| self.can_edit_reference_property(p));
        }
        if !self.selected_guides.is_empty() && action == SelectNone {
            return true;
        }
        if !self.selected_guides.is_empty() {
            // Native groups and components take model geometry only. Keep
            // the ordinary part, context and annotation checks below.
            match action {
                MakeGroup | MakeComponent | Tool(super::Tool::Flip | super::Tool::Scale)
                    if !self.geometry_and_guides() => return false,
                Tool(super::Tool::Scale) if !self.hidden_selection.is_empty()
                    || self.viewport.scale_source(&self.selected).is_none() => return false,
                _ => {}
            }
        }
        if action == Delete && !self.selected_guides.is_empty() && self.selected.is_empty() {
            return self.is_native() && self.hidden_selection.is_empty();
        }
        // Owner commands must never silently promote an edge to its mesh.
        if matches!(action, MakeComponent | MakeGroup) && self.group_vertex_hint().is_some() {
            return false;
        }
        if action == MakeComponent && self.component_container_hint().is_some() {
            return false;
        }
        if action == MakeUnique && self.is_native()
            && (!self.hidden_selection.is_empty()
                || self.part_selection.as_ref().is_some_and(|p| !p.matches(&self.selected)))
        {
            return false;
        }
        if action == MakeComponent && self.component_from_parts() {
            return self.is_native()
                && self.hidden_selection.is_empty()
                && self.part_selection.as_ref().is_some_and(|p| {
                    p.matches(&self.selected) && p.parts().all(|owner| owner.has_geometry())
                });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(action, Delete | SelectNone)
            && (!self.annotations.selected_labels.is_empty()
                || !self.annotations.selected_dimensions.is_empty())
        {
            return true;
        }
        if matches!(action, Delete | SelectNone)
            && self.annotations.selected_plane.is_some() && self.is_native() && self.edit_path.is_empty()
        {
            return true;
        }
        if action == Delete
            && self.is_native()
            && self.edit_path.is_empty()
            && matches!(
                self.annotation_viewport_tool(),
                Some(crate::viewport::ViewportTool::SectionBox(..))
            )
        {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Cut && self.is_native() {
            return self.can_cut_native();
        }
        if matches!(action, Delete | MakeGroup) && self.local_selection() {
            return self.is_native()
                && self.hidden_selection.is_empty()
                && self.part_selection.as_ref().is_some_and(|p| {
                    p.partial()
                        && p.matches(&self.selected)
                        && p.parts().all(|p| {
                            matches!(action, Delete)
                                || p.has_geometry()
                                || p.closed()
                                    && self.outliner_groups.iter().any(|g| {
                                        g.id == p.id
                                            && !g.solid_text
                                            && (!g.component || g.definition.is_some())
                                    })
                        })
                });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == Hide && self.is_native() {
            if !self.hidden_selection.is_empty() || self.selected.is_empty() {
                return false;
            }
            if let Some(parts) = self.part_selection.as_deref() {
                return parts.matches(&self.selected)
                    && parts.parts().all(|p| {
                        if p.closed() {
                            self.edit_path.is_empty() || self.editable_closed_child(&p.id)
                        } else {
                            p.has_geometry()
                        }
                    });
            }
            return self.edit_instances.is_none()
                && !self.local_selection()
                && (self.edit_path.is_empty()
                    || self.editable_child_selection(formo_api::MAX_GROUP_MEMBERS));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == AssignLayer && self.is_native() && self.annotations.selected_plane.is_some() {
            return self.selected_section_layer().is_some()
                && self.python_console.edit_ids.is_empty() && self.edit_instances.is_none()
                && self.selected.is_empty() && self.hidden_selection.is_empty()
                && self.part_selection.is_none() && self.selected_guides.is_empty()
                && !self.has_selected_annotations() && self.reference_image.selected.is_empty()
                && self.gesture.section_motion().is_none() && !self.layers.is_empty();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == AssignLayer && self.is_native() && !self.reference_image.selected.is_empty() {
            // Placed images have no object IDs. A stale picture must not fall
            // through to an owner or a drawing row that happens to be selected.
            let pictures = self.reference_selection();
            return !pictures.is_empty()
                && self.python_console.edit_ids.is_empty() && self.edit_instances.is_none()
                && self.selected.is_empty() && self.hidden_selection.is_empty()
                && self.part_selection.is_none() && self.selected_guides.is_empty()
                && !self.has_selected_annotations() && self.annotations.selected_plane.is_none()
                && !self.reference_image.active()
                && pictures.iter().all(|p| self.can_edit_reference_property(p));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if action == AssignLayer && self.is_native() && self.local_layer_selection() {
            return self.hidden_selection.is_empty()
                && !self.layers.is_empty()
                && !matches!(self.gesture, Gesture::Move { .. } | Gesture::MoveLinked { .. }
                    | Gesture::MoveBoundary { .. } | Gesture::MoveGuide { .. })
                && self.part_selection.as_deref().is_none_or(|pick| {
                    pick.matches(&self.selected)
                        && pick.parts().all(|p| p.vertices.is_empty() && (p.whole || p.has_geometry()))
                })
                && (self.project_rows_editable() || self.member_layer_selection());
        }
        if matches!(
            action,
            Cut | Hide | AssignLayer | Lock | Rename | RenameSelection | Tool(super::Tool::Scale)
        ) && self.local_selection()
        {
            return false;
        }
        let group = |id: &String| self.selection_objects(id).any(|obj| obj.kind == "group");
        let groups = || !self.selected.is_empty() && self.selected.iter().all(group);
        match action {
            ToggleSectionBox => self.can_toggle_section_box(),
            ExpandView => self.has_multiple_views(),
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(_) => !self.viewport.locked && self.viewport.has_rect(),
            Standard(_) | Isometric | ToggleProjection | Perspective | TwoPoint | Parallel
            | CameraSettings | FitModel | FitSelection
                if self.viewport.locked =>
            {
                false
            }
            CopyPath => self.document_path.is_some(),
            #[cfg(not(target_arch = "wasm32"))]
            PythonConsole => self.private_desktop_token().is_some(),
            ExportImage | ExportModel => !self.delivery.busy && self.viewport.has_rect(),
            ExportViewSvg | ExportViewDxf => self.viewport.has_rect(),
            ExportVideo => {
                !self.delivery.busy && if self.is_native() {
                    self.viewport.can_capture() && !self.views.is_empty()
                        && self.views.iter().all(|v| v.camera.is_some())
                } else {
                    self.delivery.video_available && self.views.len() > 1
                }
            }
            Undo if self.texture_position.open() => self.texture_position.can_undo(),
            Undo => self.can_undo || self.gesture.drawing_line(),
            Redo if self.texture_position.open() => false,
            Redo => self.can_redo,
            RepeatLast => self
                .last_repeatable
                .is_some_and(|last| self.enabled(last, _ctx)),
            #[cfg(not(target_arch = "wasm32"))]
            Copy if self.is_native() => self.can_copy_native(),
            #[cfg(not(target_arch = "wasm32"))]
            Paste if self.is_native() => self.current_clip().is_some(),
            #[cfg(not(target_arch = "wasm32"))]
            PasteInPlace if self.is_native() => self.can_paste_in_place(),
            Paste | PasteInPlace => self.can_paste,
            #[cfg(not(target_arch = "wasm32"))]
            FitSelection if !self.reference_image.selected.is_empty() => {
                let pictures = self.reference_selection();
                !pictures.is_empty() && pictures.iter().all(|p| self.can_edit_reference(p))
            }
            FitSelection => {
                !self.selected.is_empty()
                    || !self.selected_guides.is_empty()
                    || !self.annotations.selected_dimensions.is_empty()
                    || !self.annotations.selected_labels.is_empty()
            }
            Cut | Copy | Delete | Hide => !self.selected.is_empty(),
            #[cfg(not(target_arch = "wasm32"))]
            SelectAll | InvertSelection
                if self.is_native()
                    && self.edit_path.is_empty()
                    && self.viewport.has_selectable_guides_or_dimensions() =>
            {
                true
            }
            SelectAll | InvertSelection => {
                self.objects.iter().any(|obj| obj.editable) || !self.editable_edges.is_empty()
            }
            JoinSegments => self.can_join_segments(),
            #[cfg(not(target_arch = "wasm32"))]
            FillLoops => self.hidden_selection.is_empty() && self.viewport.selected_wire(&self.selected),
            SelectNone => {
                !self.selected.is_empty()
                    || !self.hidden_selection.is_empty()
                    || self.focused_object.is_some()
            }
            ExpandSelection(expansion) => self.can_expand_selection(expansion),
            EnterGroup => self.enter_group_target().is_some(),
            Rename => self.selected.len() == 1 && group(&self.selected[0]),
            Tool(super::Tool::ChangeAxes) if self.is_native() => self.axes_target().is_some(),
            Tool(super::Tool::ChangeAxes) => self.selected.len() == 1 && group(&self.selected[0]),
            RenameSelection => self.rename_rows().nth(1).is_some(),
            EditSolidText => self.solid_text_target().is_some(),
            LeaveGroup => !self.edit_path.is_empty(),
            #[cfg(not(target_arch = "wasm32"))]
            MakeGroup if self.is_native() => {
                self.hidden_selection.is_empty()
                    && (1..=formo_api::MAX_GROUP_MEMBERS).contains(&self.selected.len())
            }
            #[cfg(not(target_arch = "wasm32"))]
            Explode if self.is_native() => {
                self.hidden_selection.is_empty()
                    && self.selected.len() == 1
                    && (self.picture_to_release().is_some() || self.selected_container().is_some_and(|row| !row.component))
            }
            MakeGroup => {
                self.can_group
                    && !self.selected.is_empty()
                    && !(self.selected.len() == 1 && group(&self.selected[0]))
            }
            MakeComponent => self.can_make_component(),
            #[cfg(not(target_arch = "wasm32"))]
            ReplaceComponent if self.is_native() => self.can_replace_components(),
            MakeUnique => self.unique_targets().is_ok_and(|ids| !ids.is_empty()),
            ReplaceComponent => !self.component_targets().is_empty(),
            SplitComponent => self.split_component_target().is_some(),
            Explode => self.can_group && groups(),
            Lock => (!self.is_native() || (self.hidden_selection.is_empty()
                && self.selected_guides.is_empty()
                && self.annotations.selected_labels.is_empty()
                && self.annotations.selected_dimensions.is_empty()))
                && groups(),
            UnhideLast => self.can_unhide_last,
            UnhideAll => self.can_unhide_all,
            Show => {
                !self.hidden_selection.is_empty()
                    || self.focused_object().is_some_and(|obj| obj.hidden)
            }
            Unlock => self.focused_object().is_some_and(|obj| obj.locked && self.can_unlock_row(&obj.id)),
            #[cfg(not(target_arch = "wasm32"))]
            AlignFace => self.align_face_target().is_some(),
            ReverseFaces | OrientFaces => {
                self.hidden_selection.is_empty()
                    && self.part_selection.as_deref().is_some_and(|p| {
                        p.matches(&self.selected)
                            && p.parts().all(|part| !part.closed())
                            && (if action == OrientFaces {
                                p.counts()[2] == 1
                            } else {
                                p.counts()[2] != 0
                            })
                    })
            }
            #[cfg(not(target_arch = "wasm32"))]
            SoftenEdges | HardenEdges if self.is_native() => {
                self.hidden_selection.is_empty()
                    && self
                        .part_selection
                        .as_ref()
                        .filter(|p| p.matches(&self.selected))
                        .and_then(|p| self.viewport.edges_to_style(p, action == SoftenEdges))
                        .is_some()
            }
            SoftenEdges => self.can_adjust_edges(true),
            HardenEdges => self.can_adjust_edges(false),
            AssignLayer => !self.selected.is_empty() && !self.layers.is_empty()
                && self.hidden_selection.is_empty() && self.selected_guides.is_empty()
                && self.annotations.selected_plane.is_none(),
            PreciseScale => self.precise_scale_target().is_some(),
            FlipAlong(_) | Tool(super::Tool::Flip) => self.can_flip_selection(),
            SolidTools | Solid(_) => {
                self.solid_tools.available
                    && (if self.is_native() {
                        self.edit_path.is_empty()
                    } else {
                        self.can_group
                    })
            }
            TexturePosition => self.texture_target_at_context() && !self.texture_position.open(),
            NewScene => self.viewport.has_rect(),
            _ => true,
        }
    }

    // A double-click also selects the boundary. Use the selected face row,
    // not the last grip (which can be on a boundary edge or a hole).
    #[cfg(not(target_arch = "wasm32"))]
    fn align_face_target(&self) -> Option<(&str, usize)> {
        let [id] = self.selected.as_slice() else { return None };
        let pick = self.part_selection.as_deref()?;
        let [face] = pick.faces.as_slice() else { return None };
        // A double-click on a one-face loose mesh can cover every row.
        // It still has an explicit face, unlike a closed instance.
        if !pick.matches(&self.selected) || pick.closed() || !pick.vertices.is_empty()
            || !self.hidden_selection.is_empty() || !self.selected_guides.is_empty()
            || self.has_selected_annotations() || self.annotations.selected_plane.is_some()
            || !self.reference_image.selected.is_empty() || self.viewport.locked
            || !self.idle_context_pick() || self.preview_active() || self.scene_transition_active()
            || self.walkthrough.open() || self.texture_position.open() || self.precise_scale.is_some()
            || self.solid_tools.is_open() || self.join_segments.open || self.solid_text_placement()
            || self.terrain_viewport_tool().is_some() || self.dialog.is_some()
        {
            return None;
        }
        self.editable_context_owner(id)?;
        self.editable_member_rows(pick).then_some((id.as_str(), *face))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn editable_context_owner(&self, id: &str) -> Option<()> {
        let owner = self.layer_owner(id)?;
        let path = &self.python_console.edit_ids;
        if !owner.editable || owner.hidden || owner.locked || owner.placement.is_none()
            || path.len() != self.edit_path.len() || self.modeling.revision().is_none()
            || self.modeling.document_id().is_none()
        {
            return None;
        }
        // An open component is the selected occurrence itself. In an open
        // group the selected loose mesh must instead be its direct child.
        let parents = if self.edit_instances.is_some() {
            let (leaf, parents) = path.split_last()?;
            if leaf != id { return None }
            parents
        } else {
            path.as_slice()
        };
        let mut rows = self.outliner_groups.iter();
        for (depth, target) in parents.iter().map(String::as_str).chain(std::iter::once(id)).enumerate() {
            let row = rows.find(|row| row.id == target)?;
            if row.depth != depth || row.parent.as_ref() != parents[..depth].last()
                || row.component != (depth == parents.len() && self.edit_instances.is_some())
                || row.hidden || row.locked || row.picture || row.billboard
                || !self.layers.iter().any(|l| l.name == row.layer && l.visible && !l.locked)
            {
                return None;
            }
        }
        Some(())
    }

    fn view_selection_bounds(&self) -> Option<crate::viewport::Bounds> {
        self.viewport.framing_bounds(
            &self.selected,
            self.part_selection.as_deref(),
            &self.selected_guides,
            &self.annotations.selected_dimensions,
            &self.annotations.selected_labels,
        )
    }

    // Only an explicit zoom frames pictures. Projection changes keep their
    // existing pivot, even when a reference image is selected.
    fn zoom_selection_bounds(&self) -> Option<crate::viewport::Bounds> {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.reference_image.selected.is_empty() {
            return self.viewport.reference_bounds(
                self.reference_selection().iter().map(|p| p.material.as_str()),
            );
        }
        self.view_selection_bounds()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn family_group_hint(&self) -> &'static str {
        self.t(
            "Grouping inside a component is unavailable. Exit editing to group whole instances.",
            "暂不支持在组件内部建组。要把整个实例建组，请先退出组件编辑。",
        )
    }

    fn group_vertex_hint(&self) -> Option<&'static str> {
        let pick = self.part_selection.as_ref()?;
        (self.is_native()
            && pick.parts().any(|p| !p.vertices.is_empty())
            && !self.viewport.can_copy_parts(pick))
        .then(|| self.t(
            "Select an edge or face containing each vertex, or deselect the extra vertices.",
            "请选中每个顶点所在的边或面，或取消选择多余的顶点。",
        ))
    }

    // Menus and the shortcut explain the same disabled command. Keep the
    // per-frame path independent of document queries and mesh evaluation.
    #[cfg(not(target_arch = "wasm32"))]
    fn group_block_hint(&self) -> Option<&'static str> {
        if !self.is_native() || self.busy || self.session.is_none() || self.sheets_active() {
            return None;
        }
        if let Some(check) = self.container_group_check() {
            return check.err();
        }
        Some(if self.edit_instances.is_some() {
            self.family_group_hint()
        } else if !self.hidden_selection.is_empty() {
            self.t("Deselect hidden items before grouping.", "请先取消选择隐藏项，再建组。")
        } else if self.annotations.selected_plane.is_some()
            || self.has_selected_annotations() && !self.can_retain_project_rows()
        {
            self.t("Select editable model geometry at the project root. Deselect section planes.",
                "请在项目顶层选择可编辑几何，并取消选择剖面。")
        } else if !self.reference_selection().is_empty() {
            self.t("Select editable reference images separately.", "请单独选择可编辑的参考图。")
        } else if self.selected.is_empty() && !self.selected_guides.is_empty() {
            self.t("A guide alone cannot form a group. Select edges or faces.",
                "辅助线或辅助点不能单独建组。请选择边或面。")
        } else if self.part_selection.as_ref().is_some_and(|p|
            p.parts().any(|row| !row.vertices.is_empty() && !row.has_geometry()))
        {
            self.t("A vertex alone cannot form a group. Select an edge or face.",
                "单独的顶点不能建组。请选择边或面。")
        } else if let Some(hint) = self.group_vertex_hint() {
            hint
        } else if self.selected.is_empty() {
            self.t("Select edges, faces or objects to group.", "请先选择要建组的边、面或对象。")
        } else if self.selected.len() > formo_api::MAX_GROUP_MEMBERS {
            self.t("Select fewer objects to group.", "选中的对象过多，请减少选择后再建组。")
        } else {
            self.t("Select editable geometry in the current context.",
                "请选择当前编辑范围内可编辑的几何。")
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn explain_family_group(&mut self) {
        let (Some(host), Some(session), Some(base), Some(expected), Some(part)) = (
            self.native.as_ref(), self.session.as_deref(), self.modeling.revision(),
            self.edit_instances, self.part_selection.as_ref(),
        ) else { return };
        if self.busy || !part.others.is_empty() || part.closed() {
            return;
        }
        let result = host.check_family_group(
            session, base, &self.python_console.edit_ids, expected,
            formo_api::ElementSelection {
                id: part.id.clone(), expected: None, elements: part.elements(),
            },
            self.chinese,
        );
        self.error = Some(result.err().unwrap_or_else(|| self.family_group_hint().into()));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn member_component_hint(&self) -> Option<&'static str> {
        if self.edit_instances.is_some() {
            return Some(self.t(
                "Exit component editing before making another component.",
                "请先退出组件编辑，再制作其他组件。",
            ));
        }
        if let Some(hint) = self.group_vertex_hint() {
            return Some(hint);
        }
        // Only a writable, direct, loose occurrence has an editable source
        // in this ordinary group's drawing. Closed children have no such slot.
        let valid = self.python_console.edit_ids.len() == self.edit_path.len()
            && self.hidden_selection.is_empty()
            && self.selected_guides.is_empty()
            && !self.has_selected_annotations()
            && self.annotations.selected_plane.is_none()
            && self.reference_image.selected.is_empty()
            && matches!(self.selected.as_slice(), [id] if self.layer_owner(id)
                .is_some_and(|o| o.placement.is_some() && o.editable && !o.locked && !o.hidden))
            && self.viewport.editable_source(&self.selected).is_some()
            && self.layers.iter().any(|l| l.name == formo_api::DEFAULT_LAYER && l.visible && !l.locked)
            && match &self.part_selection {
                Some(p) => p.matches(&self.selected) && !p.closed() && p.has_geometry(),
                None => !self.local_selection(),
            };
        (!valid).then(|| self.t(
            "Select loose edges or faces from one editable mesh in this group.",
            "请只选择当前组内同一个可编辑散网格的边或面。",
        ))
    }

    // ComponentElements accepts only loose rows. A GroupObjects container
    // cannot be promoted either. Explain the same limit for G and the menus.
    fn component_container_hint(&self) -> Option<&'static str> {
        if !self.is_native() || self.busy
            || self.selected.is_empty() || self.sheets_active()
        {
            return None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.edit_path.is_empty() {
            return self.member_component_hint();
        }
        if let Some(hint) = self.group_vertex_hint() {
            return Some(hint);
        }
        let container = if let Some(part) = &self.part_selection {
            part.parts().any(|p| p.closed())
        } else {
            let ids: std::collections::HashSet<_> = self.selected.iter().collect();
            self.outliner_groups.iter().any(|row| {
                row.parent.as_ref().is_some_and(|parent| ids.contains(parent))
                    || ids.len() > 1 && row.component && ids.contains(&row.id)
            })
        };
        container.then(|| self.t(
            "This selection would create a nested component. Select loose edges or faces to make a component, or use Make Group.",
            "当前选区需要嵌套组件，暂不支持。请单独选择散边或面制作组件，或使用建组。",
        ))
    }

    // A child link distinguishes a container from a leaf even when a legacy
    // component also has geometry of its own.
    #[cfg(not(target_arch = "wasm32"))]
    fn selected_container(&self) -> Option<&crate::api::OutlinerGroup> {
        let [id] = self.selected.as_slice() else { return None };
        let row = self.outliner_groups.iter().find(|row| &row.id == id)?;
        self.outliner_groups.iter().any(|g| g.parent.as_ref() == Some(id)).then_some(row)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn component_explode_hint(&self, row: &crate::api::OutlinerGroup) -> Option<&'static str> {
        if !self.single_root_container(&row.id) || self.needs_ungroup_rows() {
            return Some(self.t(
                "Exit editing and select one whole top-level component by itself.",
                "请退出编辑，单独选中一个完整的顶层组件。",
            ));
        }
        // A non-owning copy can offer both commands. Exploding it keeps
        // the child definitions shared with the original placements.
        if row.container_explode {
            return None;
        }
        if row.container_unique {
            return Some(self.t(
                "This shared component cannot be exploded directly. Check saved scenes or use Make Unique.",
                "此共享组件无法直接炸开。请检查已保存的场景，或先将组件独立化。",
            ));
        }
        Some(self.t(
            "This component cannot be exploded. Check its contents, layers and saved scenes.",
            "此组件无法炸开。请检查其内容、图层和已保存的场景。",
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn disabled_hint(&self, action: Action) -> Option<&'static str> {
        match action {
            MakeGroup => self.group_block_hint(),
            MakeComponent => self.component_container_hint(),
            MakeUnique => self.unique_hint(),
            Explode if self.is_native() && !self.busy && self.selected.len() == 1 && self.idle_context_pick() => {
                self.selected_container().filter(|row| row.component)
                    .and_then(|row| self.component_explode_hint(row))
            }
            Explode if self.is_native() && !self.busy && self.selected.len() > 1 && self.idle_context_pick() => {
                self.check_ungroup_many().err()
            }
            Copy | Cut => self.vertex_clipboard_hint(action == Cut),
            Paste | PasteInPlace => self.paste_scope_hint(),
            _ => None,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn explain_disabled(&self, action: Action, item: &egui::Response) -> bool {
        let Some(hint) = self.disabled_hint(action) else { return false; };
        #[cfg(any(test, feature = "qa-benchmark"))]
        if action == MakeUnique || action == Explode && item.interact_rect.contains(item.rect.center()) {
            let key = if action == MakeUnique { "qa-unique-disabled" } else { "qa-explode-disabled" };
            item.ctx.data_mut(|d| d.insert_temp(
                egui::Id::new(key), (item.rect.center(), hint.to_owned()),
            ));
        }
        item.clone().on_disabled_hover_text(hint);
        true
    }

    pub(super) fn command_menu_width(&self) -> f32 {
        if self.chinese { 320.0 } else { 376.0 }
    }

    // Keep the preceding command and popup margins clear of the scrollable rows.
    pub(super) fn member_menu_rows(
        &mut self, ui: &mut Ui, current: bool, rows: impl FnOnce(&mut Self, &mut Ui, bool, bool),
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        let explain = current && (self.edit_path.is_empty() || !self.enabled(MakeUnique, ui.ctx()))
            && self.disabled_hint(MakeUnique).is_some();
        #[cfg(not(target_arch = "wasm32"))]
        let explain_explode = if current && self.is_native()
            && (self.multiple_closed_owners() || self.selected_container().is_some_and(|row| row.component))
        {
            // Fit the plural label and Ctrl+Shift+G in both viewport and outliner popups.
            ui.set_min_width(self.command_menu_width());
            self.disabled_hint(Explode).is_some()
        } else {
            false
        };
        #[cfg(target_arch = "wasm32")]
        let (explain, explain_explode) = { let _ = current; (false, false) };
        // Locked image actions and Repeat Last can precede these rows.
        // Set the height on a child so the popup cursor stays below them.
        // Short menus shrink to their contents without showing a scrollbar.
        let header = ui.min_rect().height();
        let height = chrome::menu_list_height(ui.ctx().content_rect().height() - header - 48.);
        ui.scope(|ui| {
            ui.set_max_height(height);
            let mut list = egui::ScrollArea::vertical().max_height(height);
            // The viewport reuses one popup ID for different picks.
            if ui.input(|i| i.pointer.secondary_clicked()) {
                list = list.vertical_scroll_offset(0.);
            }
            list.show(ui, |ui| rows(self, ui, explain, explain_explode));
        });
    }

    pub(super) fn run(&mut self, ctx: &Context, action: Action) {
        if !self.enabled(action, ctx) {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(hint) = self.disabled_hint(action) {
                if action == MakeGroup && self.edit_instances.is_some() {
                    self.error = Some(hint.into());
                    self.explain_family_group();
                } else if matches!(action, Copy | Cut) {
                    // A disabled menu row only explains the selection. An
                    // attempted shortcut also reports what happened to Paste.
                    let state = if action == Copy {
                        self.t("The internal geometry clipboard was cleared.", "已清空内部几何剪贴板。")
                    } else {
                        self.t("The internal geometry clipboard is unchanged.", "内部几何剪贴板内容未变。")
                    };
                    self.command_notice = Some((ctx.input(|i| i.time) + 4., format!("{hint} {state}")));
                } else {
                    self.command_notice = Some((ctx.input(|i| i.time) + 4., hint.into()));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if action == Copy && self.is_native() {
                self.paste_pending = false;
                if !self.selected_guides.is_empty()
                    || !self.annotations.selected_labels.is_empty()
                    || !self.annotations.selected_dimensions.is_empty()
                {
                    self.command_notice = Some((
                        ctx.input(|i| i.time) + 4.,
                        self.t(
                            "Could not copy this selection. The clipboard is unchanged.",
                            "无法复制当前选区，剪贴板内容未变。",
                        )
                        .into(),
                    ));
                } else {
                    // An invalid geometry pick (for example a lone vertex)
                    // must not silently paste a previous object.
                    self.clip = None;
                }
            }
            return;
        }
        if self.follow_me.is_some()
            && !matches!(action, Standard(_) | Isometric | ToggleProjection | Perspective | TwoPoint | Parallel | FitModel
                | FitSelection | ExpandView | TogglePanel | Search)
        {
            self.follow_me = None;
        }
        match action {
            New => self.request_document_action(ctx, DocumentAction::New),
            Open => self.request_document_action(ctx, DocumentAction::Open),
            ImportObj => self.choose_import(ctx, super::imports::Format::Obj),
            ImportDxf => self.choose_import(ctx, super::imports::Format::Dxf),
            ImportStl => self.choose_import(ctx, super::imports::Format::Stl),
            ImportGlb => self.choose_import(ctx, super::imports::Format::Glb),
            ImportImage => self.choose_reference_image(ctx, false),
            #[cfg(not(target_arch = "wasm32"))]
            ImportFaceMe => self.choose_reference_image(ctx, true),
            #[cfg(not(target_arch = "wasm32"))]
            InsertModel => self.choose_model_insert(),
            #[cfg(not(target_arch = "wasm32"))]
            InsertFigure => self.dialog = Some(Dialog::ScaleFigure(Box::default())),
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
            #[cfg(windows)]
            SpaceMouse => self.open_ndof(ctx),
            MaterialLibrary => self.open_materials(ctx),
            ModelInfo => self.open_model_info(),
            #[cfg(not(target_arch = "wasm32"))]
            LocalMcp => self.open_local_mcp(),
            #[cfg(not(target_arch = "wasm32"))]
            ModelRecipe => self.open_model_recipe(),
            #[cfg(not(target_arch = "wasm32"))]
            PythonConsole => self.open_python_console(),
            TexturePosition => self.open_texture_position(ctx),
            StyleLibrary => self.open_styles(ctx),
            SheetComposer => self.open_sheets(),
            #[cfg(not(target_arch = "wasm32"))]
            Extensions => self.open_extensions(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            TerrainProfile => self.start_terrain_profile(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            SiteLocation => self.open_site(super::site::Purpose::Location),
            #[cfg(not(target_arch = "wasm32"))]
            BimDelivery => self.open_bim_delivery(ctx, false),
            #[cfg(not(target_arch = "wasm32"))]
            Workspaces => self.open_workspaces(ctx),
            Section => self.start_annotation(super::annotations::AnnotationTool::Section, ctx),
            North => self.start_north(),
            #[cfg(not(target_arch = "wasm32"))]
            GeoPath => self.start_tracing(),
            SectionBox => self.add_section_box(ctx),
            ToggleSectionBox => self.toggle_section_box(ctx),
            Dimension => self.start_annotation(super::annotations::AnnotationTool::Dimension, ctx),
            TextLabel => self.start_annotation(super::annotations::AnnotationTool::Text, ctx),
            NewSolidText => self.open_solid_text(ctx, None),
            EditSolidText => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() && !self.edit_path.is_empty() {
                    self.native_scope(ctx, Vec::new(), crate::api::AfterScope::EditSign);
                    return;
                }
                if let Some(target) = self.solid_text_target() {
                    self.open_solid_text(ctx, Some(target));
                }
            }
            Present => self.begin_presentation(ctx),
            CopyPath => {
                if let Some(path) = &self.document_path {
                    ctx.copy_text(path.to_string_lossy().into_owned());
                }
            }
            ExportImage => self.open_delivery(super::ExportKind::Image, ctx),
            ExportViewSvg => self.open_vector_export("svg", ctx),
            ExportViewDxf => self.open_vector_export("dxf", ctx),
            ExportModel => self.open_delivery(super::ExportKind::Model, ctx),
            ExportVideo => self.open_delivery(super::ExportKind::Video, ctx),
            Save | SaveAs => {
                self.save(ctx, if action == SaveAs { SaveMode::As } else { SaveMode::Current });
            }
            Undo => {
                if !self.undo_texture_position() {
                    self.undo(ctx);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Redo if self.pending_layer_removal.is_some() => self.confirm_layer_removal_redo(),
            Redo => self.edit_gesture(ctx, json!({"op":"redo"}), Gesture::Idle),
            RepeatLast => {
                if let Some(last) = self.last_repeatable {
                    self.run(ctx, last);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Cut if self.is_native() => self.request_cut(),
            #[cfg(not(target_arch = "wasm32"))]
            Copy if self.is_native() => {
                self.copy_native();
                if self.error.is_none() && self.geometry_with_project_rows() {
                    self.command_notice = Some((
                        ctx.input(|i| i.time) + 4.,
                        if !self.has_selected_annotations()
                        {
                            self.t(
                                "Copied geometry only. Guides stayed in place.",
                                "已复制几何体，辅助对象未复制。",
                            )
                        } else {
                            self.t(
                                "Copied geometry only. Annotations and guides stayed in place.",
                                "仅复制几何体，标注和辅助对象保留在原位。",
                            )
                        }
                        .into(),
                    ));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Paste if self.is_native() => self.start_native_paste(),
            #[cfg(not(target_arch = "wasm32"))]
            PasteInPlace if self.is_native() => self.paste_snapshot(ctx, [0.; 3]),
            Cut => self.edit(ctx, json!({"op":"cut", "ids":self.selected})),
            Copy => {
                self.paste_pending = false;
                self.command(
                    ctx,
                    json!({"op":"copy", "ids":self.selected}),
                    Update::Clipboard,
                );
            }
            Paste => self.start_paste(ctx),
            PasteInPlace => self.edit(ctx, json!({"op":"paste_in_place"})),
            SelectAll | InvertSelection => self.select_editable(action == InvertSelection),
            JoinSegments => self.open_join_segments(ctx),
            SelectNone => self.select([], Modifiers::NONE),
            MakeComponent => self.open_make_component(ctx),
            MakeUnique => {
                let Ok(ids) = self.unique_targets() else { return };
                self.edit(ctx, json!({"op":"component_unique", "ids":ids}));
            }
            ReplaceComponent => self.open_component_replacement(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            SplitComponent if self.is_native() => self.request_split_parts(ctx),
            SplitComponent => {
                if let Some(id) = self.split_component_target() {
                    self.edit(ctx, json!({"op":"component_split", "ids":[id]}));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ExpandSelection(SelectionExpansion::Definition) if self.is_native() => {
                self.select_instances(ctx, None);
            }
            #[cfg(not(target_arch = "wasm32"))]
            ExpandSelection(
                expansion @ (SelectionExpansion::Layer | SelectionExpansion::Material),
            ) if self.is_native() => {
                if let Some(part) = self
                    .part_selection
                    .as_deref()
                    .filter(|p| p.partial())
                {
                    if let Some(next) = self.viewport.match_parts(
                        part,
                        &self.objects,
                        expansion == SelectionExpansion::Layer,
                    ) {
                        self.set_tool(super::Tool::Select);
                        self.select(next.ids(), Modifiers::NONE);
                        if !next.closed() {
                            self.part_selection = Some(next);
                        }
                    }
                } else {
                    let selected: std::collections::HashSet<_> = self.selected.iter().collect();
                    let key = |g: &crate::api::OutlinerGroup| match expansion {
                        SelectionExpansion::Layer => Some(g.layer.clone()),
                        SelectionExpansion::Material => g.material.clone(),
                        _ => None,
                    };
                    let keys: std::collections::HashSet<_> = self
                        .outliner_groups
                        .iter()
                        .filter(|g| selected.contains(&g.id))
                        .filter_map(key)
                        .collect();
                    let visible: std::collections::HashSet<_> = self
                        .objects
                        .iter()
                        .filter(|o| o.editable && !o.hidden && !o.locked)
                        .map(|o| &o.id)
                        .collect();
                    let ids: Vec<_> = self
                        .outliner_groups
                        .iter()
                        .filter(|g| {
                            visible.contains(&g.id) && key(g).is_some_and(|k| keys.contains(&k))
                        })
                        .map(|g| g.id.clone())
                        .collect();
                    self.set_tool(super::Tool::Select);
                    self.select(ids, egui::Modifiers::NONE);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            ExpandSelection(expansion) if self.is_native() => {
                if let Some(part) = self.part_selection.as_deref().and_then(|part| {
                    self.viewport
                        .expand_parts(part, expansion == SelectionExpansion::BoundingEdges)
                }) {
                    self.set_tool(super::Tool::Select);
                    self.select(part.ids(), Modifiers::NONE);
                    self.part_selection = Some(part);
                } else {
                    self.error = Some(
                        self.t(
                            "No editable boundary in this selection.",
                            "选区内没有可编辑的边界。",
                        )
                        .into(),
                    );
                }
            }
            ExpandSelection(expansion) => self.command(
                ctx,
                json!({"op":"selection_expand", "ids":self.selected, "mode":expansion.command()}),
                Update::Selection,
            ),
            Delete if self.sheets_active() => self.remove_sheet_item(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            Delete if self.request_reference_removal() => {}
            #[cfg(not(target_arch = "wasm32"))]
            Delete if !self.annotations.selected_dimensions.is_empty() => {
                if self.selected.is_empty()
                    && self.hidden_selection.is_empty()
                    && self.selected_guides.is_empty()
                    && self.annotations.selected_labels.is_empty()
                {
                    self.remove_dimensions(self.annotations.selected_dimensions.clone())
                } else {
                    self.request_removal()
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Delete if self.is_native() && self.request_section_removal(ctx) => {}
            #[cfg(not(target_arch = "wasm32"))]
            Delete if !self.annotations.selected_labels.is_empty() => {
                if self.labels_only() {
                    self.remove_labels(self.annotations.selected_labels.clone());
                } else {
                    self.request_removal();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Delete
                if self.is_native()
                    && !self.selected_guides.is_empty()
                    && self.selected.is_empty() =>
            {
                let ids: Vec<_> = self
                    .selected_guides
                    .keys()
                    .map(|index| format!("guide:{index}"))
                    .collect();
                self.request_guide_removal(&ids, true);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Delete if self.is_native() => self.request_removal(),
            #[cfg(not(target_arch = "wasm32"))]
            MakeGroup if !self.reference_selection().is_empty() => self.group_reference(ctx, None),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if self.is_native() && self.needs_ungroup_rows() => {
                if let Some(ids) = self.ungroup_targets() {
                    self.edit(ctx, json!({"op":"explode", "ids":ids}));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Explode if !self.reference_selection().is_empty() => self.review_image_explosion(),
            #[cfg(not(target_arch = "wasm32"))]
            Lock if self.is_native() && !self.selected.is_empty() && self.needs_lock_rows() => {
                let Some(ids) = self.mixed_lock_targets() else { return };
                self.edit(ctx, json!({"op":"object_lock", "ids":ids}));
            }
            #[cfg(not(target_arch = "wasm32"))]
            Lock if !self.reference_selection().is_empty() => return self.lock_reference_selection(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            Explode if self.picture_to_release().is_some() => self.release_picture(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            MakeGroup if self.is_native() && self.local_selection() => {
                if let Some(part) = &self.part_selection {
                    let (whole, parts) = part.split_owners();
                    self.edit(ctx,json!({"op":"make_group","parts":parts,"whole":whole,"name":self.t("Group","组")}));
                }
            }
            MakeGroup if self.is_native() => {
                self.edit(
                    ctx,
                    json!({"op":"make_group","ids":self.selected,"name":self.t("Group", "组")}),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            Hide if self.is_native() && self.part_selection.is_some() => {
                if let Some(cmd) = self
                    .viewport
                    .hide_targets(self.part_selection.as_ref().unwrap())
                {
                    self.edit_gesture(ctx, cmd, super::Gesture::Idle);
                }
            }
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
            UnhideAll | UnhideLast => self.edit(
                ctx,
                json!({"op":"unhide_objects","last":action==UnhideLast}),
            ),
            Show => {
                let ids = if self.hidden_selection.is_empty() {
                    self.focused_object.iter().cloned().collect()
                } else {
                    self.selected
                        .iter()
                        .chain(&self.hidden_selection)
                        .cloned()
                        .collect::<Vec<_>>()
                };
                self.edit(ctx, json!({"op":"object_show", "ids":ids}));
            }
            Unlock => self.edit(ctx, json!({"op":"object_unlock", "id":self.focused_object})),
            #[cfg(not(target_arch = "wasm32"))]
            OrientFaces => {
                let (Some(host), Some(session), Some(revision), Some(part)) = (
                    self.native.as_ref(),
                    self.session.as_deref(),
                    self.modeling.revision(),
                    self.part_selection.as_deref(),
                ) else {
                    return;
                };
                let Some(source) = part.parts().find(|p| !p.faces.is_empty()) else {
                    return;
                };
                match host.faces_to_orient(
                    session,
                    revision,
                    &self.python_console.edit_ids,
                    &source.id,
                    source.faces[0],
                    &self.layers,
                ) {
                    Ok(faces) if faces.is_empty() => {
                        self.error = None;
                        self.command_notice = Some((
                            ctx.input(|i| i.time) + 3.0,
                            self.t("Connected faces already match.", "相连面的方向已一致。").into(),
                        ));
                        ctx.request_repaint_after(std::time::Duration::from_secs(3));
                    }
                    Ok(faces) => self.edit_gesture(
                        ctx,
                        json!({"op":"reverse_faces","faces":{(source.id.clone()):faces}}),
                        super::Gesture::Idle,
                    ),
                    Err(error) => self.error = Some(error),
                }
            }
            #[cfg(target_arch = "wasm32")]
            OrientFaces => {}
            ReverseFaces => {
                if let Some(part) = self.part_selection.as_deref() {
                    let faces: std::collections::BTreeMap<_, _> = part
                        .parts()
                        .filter(|p| !p.faces.is_empty())
                        .map(|p| (&p.id, &p.faces))
                        .collect();
                    self.edit_gesture(
                        ctx,
                        json!({"op":"reverse_faces","faces":faces}),
                        super::Gesture::Idle,
                    );
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            SoftenEdges | HardenEdges if self.is_native() => {
                if let Some(part) = self.part_selection.as_ref()
                    && let Some(edges) = self.viewport.edges_to_style(part, action == SoftenEdges)
                {
                    let style = if action == SoftenEdges {
                        "soften"
                    } else {
                        "restore"
                    };
                    self.edit_gesture(
                        ctx,
                        json!({"op":"style_edges","edges":edges.as_ref(),"style":style}),
                        super::Gesture::Idle,
                    );
                }
            }
            SoftenEdges | HardenEdges => self.edit(
                ctx,
                json!({"op":"edge_soften", "ids":self.selected, "soft":action == SoftenEdges}),
            ),
            EnterGroup => {
                if let Some(id) = self.enter_group_target() {
                    self.edit_group(ctx, Some(id.to_owned()));
                }
            }
            LeaveGroup => self.edit_group(ctx, None),
            Rename => {
                if let Some(obj) = self
                    .objects
                    .iter()
                    .find(|obj| self.selected.contains(&obj.id))
                {
                    self.name_dialog(NameTarget::Object(RowTargets::capture(self)), obj.name.clone());
                }
            }
            RenameSelection => {
                self.tree_order.prepare(&self.outliner_groups, &self.layers, &mut self.layer_order);
                self.dialog = Some(Dialog::BatchRename((
                    RowTargets::capture(self),
                    BatchRename::new(self.rename_rows()),
                )));
            }
            AssignLayer => self.dialog = Some(Dialog::AssignLayer(RowTargets::capture(self))),
            #[cfg(not(target_arch = "wasm32"))]
            AlignFace => {
                if let Some((id, face)) = self.align_face_target() {
                    let id = id.to_owned();
                    if self.viewport.align_face(&id, face) {
                        ctx.request_repaint();
                    }
                }
            }
            Standard(side) => self.viewport.set_view(View::Standard(side)),
            Isometric => self.viewport.set_isometric(),
            ToggleProjection | Perspective | Parallel | TwoPoint => {
                use formo_api::viewport::Projection;
                let mode = match action {
                    TwoPoint => Projection::TwoPoint,
                    Parallel => Projection::Orthographic,
                    ToggleProjection if self.viewport.perspective() => Projection::Orthographic,
                    _ => Projection::Perspective,
                };
                let selection = self.view_selection_bounds();
                self.viewport.switch_projection(mode, selection);
            }
            CameraSettings => self.open_camera_settings(),
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(mode) => self.open_walkthrough(mode),
            LockView => {
                self.viewport.toggle_view_lock();
                self.mark_document_changed();
            }
            ExpandView => self.expand_active_view(),
            FitModel => self.fit_visible_views(|pane| pane.fit()),
            FitSelection => {
                if let Some(bounds) = self.zoom_selection_bounds() {
                    self.fit_visible_views(|pane| pane.fit_bounds(bounds));
                }
            }
            MoveElement => {
                if self.part_selection.take().is_some() {
                    self.selected.clear();
                }
                self.set_tool(super::Tool::Move);
                self.gesture = super::Gesture::PickLinked;
            }
            FillLoops => {
                self.set_tool(super::Tool::Select);
                self.edit(ctx, json!({"op":"fill_loops","id":self.selected[0],
                    "eye": self.viewport.camera_pose().eye()}));
            }
            PreciseScale => self.open_precise_scale(),
            FlipAlong(axis) => self.flip_selection(ctx, axis, false),
            SolidTools => self.open_solid_tools(ctx, SolidOperation::Union, false),
            Solid(operation) => self.open_solid_tools(ctx, operation, true),
            FollowMe => self.start_follow_me(),
            Tool(tool) => self.set_tool(tool),
            ShowPanel(panel) => {
                if self.sheets_active() {
                    self.close_sheets();
                }
                self.precise_scale = None;
                self.solid_tools.close();
                self.texture_position.close();
                self.join_segments.close();
                #[cfg(not(target_arch = "wasm32"))]
                self.walkthrough.close();
                if panel != Panel::Components {
                    self.cancel_component_placement();
                    self.cancel_component_replacement();
                }
                #[cfg(not(target_arch = "wasm32"))]
                if panel != Panel::Terrain {
                    self.cancel_terrain_placement();
                }
                self.panel = panel;
                if !self.inspector_visible(ctx) {
                    self.inspector_open = Some(true);
                }
                #[cfg(not(target_arch = "wasm32"))]
                if panel == Panel::SolidInspector {
                    self.open_solid_inspector();
                }
                #[cfg(not(target_arch = "wasm32"))]
                if panel == Panel::AiAssistant {
                    self.open_assistant(ctx);
                }
                #[cfg(windows)]
                if panel == Panel::PhotoMatch {
                    self.open_photo_match(ctx);
                }
                #[cfg(not(target_arch = "wasm32"))]
                self.remember_workspace_panel(ctx);
            }
            TogglePanel => {
                self.precise_scale = None;
                self.solid_tools.close();
                self.texture_position.close();
                self.join_segments.close();
                #[cfg(not(target_arch = "wasm32"))]
                self.walkthrough.close();
                self.inspector_open = Some(!self.inspector_visible(ctx));
                #[cfg(not(target_arch = "wasm32"))]
                self.remember_workspace_panel(ctx);
            }
            FindObject => {
                self.run(ctx, ShowPanel(Panel::Structure));
                self.focus_outliner = true;
            }
            NewLayer => self.name_dialog(NameTarget::NewLayer, self.unique_layer_name()),
            NewScene => self.name_dialog(
                NameTarget::NewScene(self.scene_destination()),
                self.unique_scene_name(),
            ),
            Search => {
                self.tools_open = !self.tools_open;
                if self.tools_open {
                    self.command_search.clear();
                    self.focus_commands = true;
                    self.command_choice = 0;
                    self.command_composing = false;
                    self.command_return_focus = ctx.memory(|memory| memory.focused());
                    egui::Popup::close_all(ctx);
                } else if let Some(id) = self.command_return_focus.take() {
                    ctx.memory_mut(|memory| memory.request_focus(id));
                }
            }
            About => self.open_about(ctx),
            Documentation => self.open_documentation(ctx),
            ReleaseNotes => self.open_release_notes(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            CustomizeRail => {
                self.dialog = Some(Dialog::Rail(super::tool_rail::Editor::new(
                    &self.rail_tools,
                )))
            }
            Shortcuts => {
                self.shortcuts.open();
                self.dialog = Some(Dialog::Shortcuts);
            }
        }
        // Search and information dialogs can open while a confirmed tool
        // is still waiting on the document. Invalidate it in this frame.
        #[cfg(not(target_arch = "wasm32"))]
        self.check_pending_tool(ctx);
        match action {
            JoinSegments if self.join_segments.open => self.last_repeatable = Some(action),
            Tool(tool) if !matches!(tool,
                super::Tool::Select | super::Tool::Orbit | super::Tool::Pan | super::Tool::Zoom
                | super::Tool::ZoomWindow | super::Tool::ChangeAxes) => self.last_repeatable = Some(action),
            MakeGroup | Explode | Hide | Lock | MakeUnique | SplitComponent | FlipAlong(_)
                | ReverseFaces | OrientFaces | SoftenEdges | HardenEdges if self.busy => self.pending_repeatable = Some(action),
            _ => {}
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

    pub(super) fn has_selected_annotations(&self) -> bool {
        !self.annotations.selected_dimensions.is_empty() || !self.annotations.selected_labels.is_empty()
    }

    pub(super) fn copying_with_annotations(&self) -> bool {
        matches!(self.tool, Tool::Move | Tool::Rotate)
            && self.alternate_mode
            && self.has_selected_annotations()
            && (!self.selected.is_empty() || !self.selected_guides.is_empty())
    }

    pub(super) fn geometry_with_project_rows(&self) -> bool {
        self.is_native() && !self.selected.is_empty()
            && (!self.selected_guides.is_empty() || self.has_selected_annotations())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn selected_project_rows(&self) -> crate::native::ReviewedRows {
        crate::native::ReviewedRows {
            guides: self.selected_guides.keys().copied().collect(),
            dimensions: self.annotations.selected_dimensions.clone(),
            labels: self.annotations.selected_labels.clone(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn can_retain_project_rows(&self) -> bool {
        self.geometry_with_project_rows() && self.project_rows_editable()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn project_rows_editable(&self) -> bool {
        // Recheck the original rows after layer and section filtering.
        self.edit_path.is_empty()
            && self.python_console.edit_ids.is_empty()
            && self.edit_instances.is_none()
            && self.annotations.selected_plane.is_none()
            && self.reference_selection().is_empty()
            && self.annotations.selected_rows_editable()
            && self.viewport.selected_guides_editable(&self.selected_guides)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn member_layer_selection(&self) -> bool {
        if self.edit_path.is_empty()
            || self.python_console.edit_ids.len() != self.edit_path.len()
            || self.edit_instances.is_some()
            // Match Document::editable_leaf even when all rows have explicit tags.
            || !self.layers.iter().any(|l| l.name == formo_api::DEFAULT_LAYER && l.visible && !l.locked)
            || !self.selected_guides.is_empty()
            || self.has_selected_annotations()
            || self.annotations.selected_plane.is_some()
            || !self.reference_image.selected.is_empty()
        {
            return false;
        }
        let Some(pick) = self.part_selection.as_deref().filter(|p| p.partial()) else {
            return false;
        };
        // The snapshot contains only direct members of the open path.
        // A complete loose mesh in a group still uses its original rows.
        pick.parts().all(|p| {
            let Some(owner) = self.layer_owner(&p.id) else {
                return false;
            };
            if !owner.editable || owner.locked || owner.hidden {
                return false;
            }
            if p.whole {
                return p.closed()
                    && owner.placement.is_none()
                    && (!self.viewport.contains_picture(&p.id)
                        || self.outliner_groups.iter().any(|g| g.parent.as_ref() == Some(&p.id)));
            }
            self.editable_member_rows(p)
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn editable_member_rows(&self, p: &crate::viewport::PartSelection) -> bool {
        // copy_source resolves only editable loose geometry, after layer filtering.
        let Some(source) = self.viewport.copy_source(&p.id) else {
            return false;
        };
        p.edges.iter().all(|&i| {
            source.visible_edge_softness(i).is_some()
                && !source.edge_attributes(i).is_some_and(|a| a.protected)
        }) && p.faces.iter().all(|&i| {
            source.face_corners(i).next().is_some()
                && !source.face_attributes(i).is_some_and(|a| a.hidden || a.protected)
        })
    }

    pub(super) fn geometry_and_guides(&self) -> bool {
        self.is_native() && !self.selected.is_empty() && !self.selected_guides.is_empty()
    }

    pub(super) fn repeat_label(&self) -> Option<String> {
        let last = self.last_repeatable?;
        Some(format!("{}{}", self.t("Repeat ", "重复"), last.label(self)))
    }

    pub(super) fn menu_item(&mut self, ui: &mut Ui, action: Action) {
        self.menu_item_in(ui, action, false);
    }

    fn menu_item_in(&mut self, ui: &mut Ui, action: Action, _geometry_menu: bool) {
        if !action.visible(self) {
            return;
        }
        let checked = match action {
            ToggleSectionBox => self.active_section_box().is_some(),
            LockView => self.viewport.locked,
            Standard(side) => self.viewport.standard_view() == Some(side),
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(mode) => self.walkthrough.active(mode),
            Perspective => self.viewport.perspective() && !self.viewport.two_point(),
            TwoPoint => self.viewport.two_point(),
            Parallel => !self.viewport.perspective(),
            MoveElement => self.gesture.linked(),
            PreciseScale => self.precise_scale.is_some(),
            SolidTools => self.solid_tools.is_open(),
            ShowPanel(panel) => !self.sheets_active() && self.panel == panel && self.inspector_visible(ui.ctx()),
            StyleLibrary => self.panel == Panel::Styles && self.inspector_visible(ui.ctx()),
            North => self.north.active,
            #[cfg(not(target_arch = "wasm32"))]
            GeoPath => self.tracing_path(),
            #[cfg(not(target_arch = "wasm32"))]
            Tool(_) if self.tracing_path() => false,
            FollowMe => self.follow_me.is_some(),
            Tool(tool) => self.follow_me.is_none() && !self.north.active
                && !self.reference_image.active() && tool == self.tool,
            _ => false,
        };
        let shortcut = self.shortcuts.label(action, ui.ctx());
        let enabled = self.enabled(action, ui.ctx());
        let repeat = (action == RepeatLast)
            .then(|| self.repeat_label())
            .flatten();
        let title = match action {
            Cut if self.geometry_with_project_rows() => self.t("Cut Geometry Only", "仅剪切几何体"),
            Copy if self.geometry_with_project_rows() => self.t("Copy Geometry Only", "仅复制几何体"),
            MakeGroup if self.geometry_with_project_rows() => {
                self.t("Group Geometry Only", "仅将几何体建组")
            }
            MakeComponent if self.geometry_with_project_rows() => {
                self.t("Make Component from Geometry…", "仅用几何体制作组件…")
            }
            _ => repeat.as_deref().unwrap_or_else(|| action.label(self)),
        };
        let item = chrome::menu_row(ui, title, &shortcut, checked, enabled);
        #[cfg(not(target_arch = "wasm32"))]
        if !enabled && self.explain_disabled(action, &item) {
            return;
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if _geometry_menu && action == EnterGroup && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-enter"), item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if action == MakeUnique && enabled {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-unique"), item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if action == MakeGroup && enabled {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-group"), item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if _geometry_menu && action == Explode && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-explode"), item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if _geometry_menu && action == Lock && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-lock"), item.rect.center()));
        }
        #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
        if _geometry_menu && action == AlignFace && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-align-face"), item.rect.center()));
        }
        #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
        if action == FitSelection && enabled && !self.reference_image.selected.is_empty()
            && ui.clip_rect().contains(item.rect.center())
        {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-ref-fit-selection"), item.rect.center()));
        }
        #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
        if _geometry_menu && matches!(action, SoftenEdges | HardenEdges) && enabled
            && ui.clip_rect().contains(item.rect.center())
        {
            let key = if action == SoftenEdges { "qa-context-soften" } else { "qa-context-harden" };
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(key), item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if action == MakeComponent && enabled {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-make-component"), item.rect.center()));
        }
        #[cfg(any(test,feature="qa-benchmark"))]
        if action == TexturePosition && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-uv-open"), item.rect.center()));
        }
        #[cfg(any(test,feature="qa-benchmark"))]
        if action == SplitComponent && enabled {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-split-command"),item.rect.center()));
        }
        #[cfg(any(test,feature="qa-benchmark"))]
        if action == AssignLayer && enabled {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-assign-command"),item.rect.center()));
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        if _geometry_menu && action == SelectNone && enabled && ui.clip_rect().contains(item.rect.center()) {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-context-clear-selection"), item.rect.center()));
        }
        if item.clicked() {
            ui.close();
            self.run(ui.ctx(), action);
        }
    }

    pub(super) fn tools_menu(&mut self, ui: &mut Ui, width: f32) {
        let button = self.command_dropdown(ui, "toolbox", self.t("Toolbox", "工具箱"), width, true);
        chrome::menu(&button).show(|ui| {
            // The toolbox carries the same long names and bindings as Tools and Draw.
            ui.set_width(self.command_menu_width());
            self.menu_item(ui, Search);
            #[cfg(not(target_arch = "wasm32"))]
            self.menu_item(ui, CustomizeRail);
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(chrome::menu_list_height(ui.ctx().content_rect().height() - 220.0))
                .show(ui, |ui| {
                    for &action in TOOLS.iter().chain(DRAW) {
                        self.menu_item(ui, action);
                    }
                });
        });
    }

    /// Keep opposite faces together, without a second fly-out. All seven
    /// entries still use the command's usual permissions and shortcut label.
    pub(super) fn standard_views(&mut self, ui: &mut Ui) {
        use CubeFace::*;
        ui.columns(2, |cols| {
            cols[0].horizontal(|ui| {
                ui.set_height(chrome::MENU_ROW_HEIGHT);
                ui.add_space(chrome::SELECTION_LABEL_INSET);
                ui.label(egui::RichText::new(self.t("Standard Views", "标准视图"))
                    .font(chrome::medium(15.)).color(chrome::colors(ui).muted));
            });
            self.menu_item(&mut cols[1], Isometric);
            for (left, right) in [(Top, Bottom), (Front, Back), (Right, Left)] {
                self.menu_item(&mut cols[0], Standard(left));
                self.menu_item(&mut cols[1], Standard(right));
            }
        });
    }

    // End the first page of a submenu on a complete row. Only visible
    // commands and the gaps above them contribute to its height.
    fn submenu_height(&self, group: &[Action], room: f32) -> f32 {
        if group == CAMERA {
            // The standard views use a separate two-column header.
            return chrome::menu_list_height(room);
        }
        let mut height = chrome::MENU_ROW_HEIGHT;
        let mut rows = 0;
        let mut gaps = 0.;
        for &action in group {
            if !action.visible(self) {
                continue;
            }
            gaps += action.menu_gap();
            rows += 1 + usize::from(action == SelectNone); // Select submenu
            let bottom = chrome::menu_rows_height(rows) + gaps;
            if bottom > room {
                break;
            }
            height = bottom;
        }
        height
    }

    pub(super) fn main_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(224.0);
        for ((en, zh), group) in [
            (("File", "文件"), FILE),
            (("Edit", "编辑"), EDIT),
            (("Camera", "相机"), CAMERA),
            (("Draw", "绘制"), DRAW),
            (("Tools", "工具"), TOOLS),
            (("Window", "窗口"), WINDOW),
            (("Help", "帮助"), HELP),
        ] {
            if group == CAMERA || group == WINDOW {
                ui.add_space(8.0);
            }
            ui.menu_button(self.t(en, zh), |ui| {
                ui.set_width(self.command_menu_width());
                let room = (ui.ctx().content_rect().height() - 190.0).clamp(196., 760.);
                let height = self.submenu_height(group, room);
                ui.set_max_height(height);
                egui::ScrollArea::vertical()
                    .id_salt(("main-menu", en))
                    .auto_shrink([false, true])
                    .max_height(height)
                    .show(ui, |ui| {
                        if group == CAMERA {
                            self.standard_views(ui);
                            ui.separator();
                        }
                        for &action in group {
                            let gap = action.menu_gap();
                            if gap > 0. && action.visible(self) {
                                ui.add_space(gap);
                            }
                            self.menu_item(ui, action);
                            if action == SelectNone {
                                self.selection_menu(ui, false);
                            }
                        }
                    });
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn idle_context_pick(&self) -> bool {
        // A completed Move-handle turn still accepts angle corrections.
        matches!(self.gesture, Gesture::Idle) && !self.rotating_from_move
            && self.array_seed.is_none() && self.transform_preview.is_none()
            && !self.part_copy_blocked && !self.viewport.has_model_press()
            && self.viewport.shows_model() && !self.paste_pending
            && self.confirm.is_none() && !self.document_modal()
            && self.annotation_viewport_tool().is_none()
            && !self.component_placement_active() && !self.plugin_tool_active()
            && !self.reference_image.active() && !self.tracing_path()
            && self.follow_me.is_none() && !self.north.active
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn can_pick_direct(&self) -> bool {
        self.is_native() && !self.busy && self.tool == Tool::Select
            && self.idle_context_pick()
            && !self.preview_active() && !self.solid_text_placement()
            && self.terrain_viewport_tool().is_none()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn unlock_group_label(&self, id: &str) -> Option<String> {
        let path = &self.python_console.edit_ids;
        let object = self.layer_owner(id)?;
        if path.len() != self.edit_path.len() || object.kind != "group"
            || !object.locked || object.hidden || !self.can_unlock_row(id)
            || !self.layers.iter().any(|l| l.name == object.layer && l.visible && !l.locked)
        {
            return None;
        }
        let row = self.outliner_groups.iter().find(|g| g.id == id)?;
        if !row.locked || row.hidden || row.depth != path.len() || row.parent.as_ref() != path.last() {
            return None;
        }
        let name = if !row.name.trim().is_empty() {
            row.name.as_str()
        } else if row.component {
            self.t("Component", "组件")
        } else {
            self.t("Group", "组")
        };
        Some(format!("{}“{name}”", self.t("Unlock ", "解锁")))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn bind_direct_menu(&self, response: &egui::Response) -> Option<()> {
        if !self.can_pick_direct()
            || response.ctx.input(|i| i.pointer.primary_down() || i.pointer.middle_down())
        {
            return None;
        }
        let point = response.interact_pointer_pos()?;
        let (id, action) = if self.edit_instances.is_none()
            && let Some(id) = self.viewport.locked_face_target(point)
        {
            let label = self.unlock_group_label(&id)?;
            (id, DirectAction::UnlockGroup(label))
        } else {
            if !self.viewport.modeling_aids().show_hidden_geometry || self.scene_transition_active()
                || !self.edit_path.is_empty() && self.viewport.context_annotation(response).is_some()
            {
                return None;
            }
            let (id, edge) = self.viewport.hidden_edge_target(point)?;
            self.editable_context_owner(&id)?;
            (id, DirectAction::ShowEdge(edge))
        };
        let pick = DirectPick {
            session: self.session.clone()?,
            document: self.modeling.document_id()?.to_owned(),
            revision: self.modeling.revision()?.to_owned(),
            path: self.python_console.edit_ids.clone(),
            action,
            id,
            point,
            rect: response.rect,
            slot: self.viewport.slot(),
            camera: self.viewport.camera_pose(),
        };
        response.ctx.data_mut(|d| d.insert_temp(response.id.with("direct_pick"), pick));
        Some(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn direct_pick_menu(&mut self, ui: &mut Ui, response: &egui::Response) -> bool {
        let key = response.id.with("direct_pick");
        let Some(pick) = ui.data(|d| d.get_temp::<DirectPick>(key)) else {
            return self.unlock_image_menu(ui, response.id);
        };
        // Never replace a stale row with a different command under the pointer.
        if !self.can_pick_direct() || self.session.as_ref() != Some(&pick.session)
            || self.modeling.document_id() != Some(pick.document.as_str())
            || self.modeling.revision() != Some(pick.revision.as_str())
            || self.python_console.edit_ids != pick.path || self.viewport.slot() != pick.slot
            || self.viewport.camera_pose() != pick.camera || response.rect != pick.rect
        {
            ui.close();
            return true;
        }
        let label = match &pick.action {
            DirectAction::UnlockGroup(label) => {
                if self.edit_instances.is_some() {
                    ui.close();
                    return true;
                }
                if self.unlock_image_menu(ui, response.id) {
                    return true;
                }
                label.as_str()
            }
            DirectAction::ShowEdge(_) => {
                if !self.viewport.modeling_aids().show_hidden_geometry || self.scene_transition_active() {
                    ui.close();
                    return true;
                }
                self.t("Make Visible", "显示边线")
            }
        };
        let item = chrome::menu_row(ui, label, "", false, true).on_hover_text(label);
        #[cfg(any(test, feature = "qa-benchmark"))]
        if ui.clip_rect().contains(item.rect.center()) {
            let tag = match &pick.action {
                DirectAction::UnlockGroup(_) => "qa-context-unlock",
                DirectAction::ShowEdge(_) => "qa-context-show-edge",
            };
            ui.data_mut(|d| d.insert_temp(egui::Id::new(tag), item.rect.center()));
        }
        if item.clicked() {
            ui.close();
            match pick.action {
                DirectAction::UnlockGroup(label)
                    if self.unlock_group_label(&pick.id).as_ref() == Some(&label)
                        && self.viewport.locked_face_target(pick.point).as_ref() == Some(&pick.id) =>
                {
                    self.command(
                        ui.ctx(),
                        json!({"op":"object_unlock", "id":pick.id}),
                        Update::Edited { select_result: true, line: false },
                    );
                }
                DirectAction::ShowEdge(edge)
                    if self.editable_context_owner(&pick.id).is_some()
                        && self.viewport.hidden_edge_target(pick.point)
                            .is_some_and(|(id, index)| id == pick.id && index == edge) =>
                {
                    self.edit_gesture(
                        ui.ctx(),
                        json!({"op":"style_edges", "style":"restore", "edges":{(pick.id):[edge]}}),
                        Gesture::Idle,
                    );
                }
                _ => {}
            }
        }
        true
    }

    pub(super) fn viewport_menu(
        &mut self,
        response: &egui::Response,
        target: Option<String>,
        texture_context: Option<super::texture_position::TextureContext>,
        _plane_pick: Option<Result<u64, ()>>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        if response.secondary_clicked() {
            response.ctx.data_mut(|d| d.remove::<DirectPick>(response.id.with("direct_pick")));
            #[cfg(any(test, feature = "qa-benchmark"))]
            response.ctx.data_mut(|d| {
                for key in ["qa-context-align-face", "qa-context-soften", "qa-context-harden",
                    "qa-context-show-edge", "qa-context-unlock", "qa-context-explode", "qa-context-unique",
                    "qa-uv-open", "qa-uv-submenu", "qa-ref-fit-selection"] {
                    d.remove::<egui::Pos2>(egui::Id::new(key));
                }
                d.remove::<(egui::Pos2, String)>(egui::Id::new("qa-explode-disabled"));
                d.remove::<(egui::Pos2, String)>(egui::Id::new("qa-unique-disabled"));
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.walkthrough.open() {
            return;
        }
        if self.texture_position.open() {
            if self.dialog.is_none() && self.confirm.is_none() && !self.document_modal() {
                self.texture_position_menu(response);
            }
            return;
        }
        if self.precise_scale.is_some() || self.solid_tools.is_open() || self.join_segments.open
        {
            return;
        }
        // Keep the menu bound to the original right-click as the pointer
        // travels from the cube to the popup. Never select geometry behind it.
        let key = response.id.with("cube_menu");
        let cube_menu = if response.secondary_clicked() {
            let hit = response
                .interact_pointer_pos()
                .is_some_and(|p| self.viewport.cube_at(p));
            response.ctx.data_mut(|data| data.insert_temp(key, hit));
            hit
        } else {
            response
                .ctx
                .data(|data| data.get_temp::<bool>(key).unwrap_or(false))
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && !self.tools_open
            && self.dialog.is_none()
            && self.confirm.is_none()
            && !self.document_modal()
        {
            let picked = response
                .interact_pointer_pos()
                .filter(|_| {
                    response.secondary_clicked()
                        && !cube_menu
                        && self.tool == super::Tool::Select
                        && !self.busy
                        && self.edit_path.is_empty()
                })
                .and_then(|p| {
                    let editing = match self.annotation_viewport_tool() {
                        Some(crate::viewport::ViewportTool::SectionBox(b, _)) => Some(b),
                        Some(_) => return None,
                        None => None,
                    };
                    self.viewport
                        .section_box_at(p, editing)
                        .filter(|_| editing.is_some() || target.is_none())
                });
            let picked = match _plane_pick.filter(|_| response.secondary_clicked() && !cube_menu) {
                Some(Ok(id)) => {
                    self.select_section_plane(id);
                    Some(id)
                }
                Some(Err(())) => {
                    self.error = Some(self.t("Pick a single section frame.","请单击一条没有重叠的剖面框线。").into());
                    return;
                }
                None => {
                    if let Some(id) = picked { self.select_section_box(id); }
                    picked
                }
            };
            if self.section_menu(response, picked) {
                return;
            }
        }
        // A transform owns its selection from the first grip through any
        // repeat/array. Keep the menu available without retargeting it.
        #[cfg(not(target_arch = "wasm32"))]
        let motion = self.is_native() && matches!(self.tool, Tool::Move | Tool::Rotate);
        #[cfg(target_arch = "wasm32")]
        let motion = false;
        #[cfg(not(target_arch = "wasm32"))]
        let motion_idle = || {
            self.idle_context_pick()
                && !response.ctx.input(|i| i.pointer.primary_down() || i.pointer.middle_down())
        };
        #[cfg(target_arch = "wasm32")]
        let motion_idle = || true;
        if !cube_menu
            && response.secondary_clicked()
            && !self.busy
            && !self.tools_open
            && self.dialog.is_none()
            && (!motion || motion_idle())
        {
            #[cfg(not(target_arch = "wasm32"))]
            let pick_parts = self.tool == Tool::Select || motion;
            #[cfg(not(target_arch = "wasm32"))]
            let note = if pick_parts && self.is_native() && (motion || self.edit_path.is_empty()) {
                use crate::viewport::LeaderAction;
                match self.viewport.context_annotation(response) {
                    Some(_) if !self.edit_path.is_empty() => return,
                    Some(LeaderAction::SelectDimension(i)) => {
                        if !self.annotations.selected_dimensions.contains(&i) {
                            self.select([], Modifiers::NONE);
                            self.annotations.selected_dimensions.push(i);
                        }
                        true
                    }
                    Some(LeaderAction::Select(i)) => {
                        if !self.annotations.selected_labels.contains(&i) {
                            self.select([], Modifiers::NONE);
                            self.annotations.selected_labels.push(i);
                        }
                        true
                    }
                    Some(_) => return,
                    None => false,
                }
            } else {
                false
            };
            #[cfg(target_arch = "wasm32")]
            let note = false;
            #[cfg(not(target_arch = "wasm32"))]
            self.bind_locked_image_menu(response, note);
            #[cfg(not(target_arch = "wasm32"))]
            let part = response
                .interact_pointer_pos()
                .filter(|_| !note && pick_parts)
                .and_then(|p| {
                    self.viewport
                        .context_part(p, self.part_selection.as_ref(), target.as_deref())
                });
            #[cfg(target_arch = "wasm32")]
            let part = None::<crate::viewport::BoundaryPick>;
            #[cfg(not(target_arch = "wasm32"))]
            let direct = !note
                && !matches!(&part, Some(crate::viewport::BoundaryPick::Linked(_, grip)) if grip.kind == "guide")
                && self.bind_direct_menu(response).is_some();
            #[cfg(target_arch = "wasm32")]
            let direct = false;
            #[cfg(not(target_arch = "wasm32"))]
            let image = response.interact_pointer_pos()
                .filter(|_| !note && !direct && pick_parts && self.is_native()
                    && (motion || self.edit_path.is_empty()) && !self.reference_image.active()
                    && !matches!(&part, Some(crate::viewport::BoundaryPick::Linked(_, _))))
                .and_then(|p| self.viewport.reference_at(p));
            #[cfg(target_arch = "wasm32")]
            let image = None::<()>;
            if note || direct {
                // A direct operation must leave the previous selection intact.
                self.texture_position.context = None;
            } else if let Some(_image) = image {
                #[cfg(not(target_arch = "wasm32"))]
                if !self.reference_selection().iter().any(|p| p.material == _image.material) {
                    if !self.edit_path.is_empty() {
                        return;
                    }
                    if motion {
                        self.select(None, Modifiers::NONE);
                    }
                    self.select_reference(&_image, Modifiers::NONE);
                }
            } else if let Some(crate::viewport::BoundaryPick::Selected(part)) = part {
                // A whole row includes all its faces and edges. Only a
                // subelement selection requires an exact membership hit.
                let keep = match &self.part_selection {
                    Some(old) => std::sync::Arc::ptr_eq(old, &part),
                    None => self.selected.contains(&part.id),
                };
                if !keep {
                    self.select(part.ids(), Modifiers::NONE);
                    self.part_selection = Some(part);
                }
            } else if let Some(crate::viewport::BoundaryPick::Linked(_, ref grip)) = part
                && grip.kind == "guide"
            {
                if !self.selected_guides.contains_key(&grip.index) {
                    self.select(None, Modifiers::NONE);
                    self.selected_guides.insert(grip.index, (0, grip.anchor));
                }
            } else if part.is_some() || (motion && self.viewport.editable_source(target.as_slice()).is_some()) {
                self.select(None, Modifiers::NONE);
            } else if target.as_ref().is_none_or(|id| !self.selected.contains(id)) {
                self.select_picked_entity(target, Modifiers::NONE);
            }
            self.group_click = None;
            if !note && !direct {
                self.texture_position.context = texture_context;
            }
        }
        if self.tools_open
            || self.dialog.is_some()
            || self.confirm.is_some()
            || self.document_modal()
        {
            return;
        }
        chrome::context_menu(response).show(|ui| {
            ui.set_min_width(if self.chinese { 204.0 } else { 248.0 });
            if cube_menu {
                for action in [Perspective, TwoPoint, Parallel] {
                    self.menu_item(ui, action);
                }
                ui.separator();
                self.menu_item(ui, ToggleSectionBox);
                self.menu_item(ui, CameraSettings);
                self.menu_item(ui, LockView);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.direct_pick_menu(ui, response) {
                return;
            }
            // Reserve both columns before drawing Repeat or any scrollable commands.
            ui.set_min_width(if self.geometry_with_project_rows() {
                self.command_menu_width()
            } else if self.chinese { 256.0 } else { 312.0 });
            #[cfg(not(target_arch = "wasm32"))]
            if self.reference_selection().len() > 1 {
                self.menu_item(ui, MakeGroup);
                self.menu_item(ui, MakeComponent);
                self.menu_item(ui, Tool(super::Tool::Move));
                self.menu_item(ui, Tool(super::Tool::Rotate));
                self.menu_item(ui, Tool(super::Tool::Scale));
                self.menu_item(ui, AssignLayer);
                self.multi_reference_menu(ui);
                self.menu_item(ui, FitSelection);
                self.menu_item(ui, SelectNone);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.current_reference().is_some() {
                self.reference_menu(ui);
                return;
            }
            // A popup may survive a document refresh. Never substitute a
            // different face or pane for the one that opened this menu.
            #[cfg(not(target_arch = "wasm32"))]
            let align = {
                let key = response.id.with("align_face");
                if response.secondary_clicked() {
                    let pick = self.enabled(AlignFace, ui.ctx())
                        .then(|| (self.viewport.slot(), RowTargets::capture(self)));
                    ui.data_mut(|d| d.insert_temp(key, pick));
                }
                match ui.data(|d| d.get_temp::<Option<(usize, RowTargets)>>(key)).flatten() {
                    Some((slot, pick)) if slot == self.viewport.slot() && pick.same_parts(self)
                        && pick.current(self, ui.ctx(), AlignFace) => true,
                    Some(_) => {
                        ui.close();
                        return;
                    }
                    None => false,
                }
            };
            #[cfg(target_arch = "wasm32")]
            let align = false;
            if self.last_repeatable.is_some() {
                self.menu_item(ui, RepeatLast);
            }
            self.member_menu_rows(ui, true, |app, ui, explain_unique, explain_explode| {
                if !app.selected_guides.is_empty()
                    || app.is_native() && app.selected.is_empty() && app.has_selected_annotations()
                {
                    if app.geometry_and_guides() {
                        if app.enabled(Copy, ui.ctx()) {
                            app.menu_item(ui, Cut);
                            app.menu_item(ui, Copy);
                            ui.separator();
                        }
                        app.menu_item(ui, MakeGroup);
                        app.menu_item(ui, MakeComponent);
                        #[cfg(not(target_arch = "wasm32"))]
                        if app.picture_to_release().is_none() && (explain_explode || app.enabled(Explode, ui.ctx())) {
                            app.menu_item(ui, Explode);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if explain_unique || app.enabled(MakeUnique, ui.ctx()) {
                            app.menu_item(ui, MakeUnique);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if app.enabled(ReplaceComponent, ui.ctx()) {
                            app.menu_item(ui, ReplaceComponent);
                        }
                        for action in [Tool(super::Tool::Scale), PreciseScale, Tool(super::Tool::Flip)] {
                            if app.enabled(action, ui.ctx()) {
                                app.menu_item(ui, action);
                            }
                        }
                        ui.separator();
                    }
                    if app.enabled(AssignLayer, ui.ctx()) {
                        app.menu_item(ui, AssignLayer);
                    }
                    for action in [
                        Tool(super::Tool::Move),
                        Tool(super::Tool::Rotate),
                        FitSelection,
                        Delete,
                        SelectNone,
                    ] {
                        app.menu_item(ui, action);
                    }
                } else if app.selected.is_empty() {
                    if !app.edit_path.is_empty() {
                        app.menu_item(ui, LeaveGroup);
                    }
                    app.menu_item(ui, Paste);
                    app.menu_item(ui, PasteInPlace);
                    app.menu_item(ui, SelectAll);
                    if app.can_join_segments() {
                        app.menu_item(ui, JoinSegments);
                    }
                    app.menu_item(ui, FitModel);
                } else {
                    for &action in CONTEXT {
                        #[cfg(not(target_arch = "wasm32"))]
                        if action == AlignFace && !align {
                            continue;
                        }
                        if (action != LeaveGroup || !app.edit_path.is_empty())
                            && (!matches!(action, EnterGroup | Explode | Lock | Rename | RenameSelection | PreciseScale | Tool(super::Tool::ChangeAxes) | ReverseFaces | OrientFaces | SoftenEdges | HardenEdges)
                                || action == Explode && explain_explode
                                || app.enabled(action, ui.ctx()))
                            && (!matches!(action, MakeComponent | MakeUnique | ReplaceComponent | SplitComponent | EditSolidText)
                                || app.enabled(action, ui.ctx())
                                || action == MakeComponent && app.component_container_hint().is_some()
                                || action == MakeUnique && explain_unique)
                        {
                            app.menu_item_in(ui, action, true);
                            #[cfg(not(target_arch = "wasm32"))]
                            if action == AlignFace {
                                app.context_texture_submenu(ui);
                            }
                        }
                    }
                    // Keep the top-level menu the same height after adding Deselect All.
                    app.selection_submenu(ui, true, true);
                    if app.is_native()
                        && app.enabled(SolidTools, ui.ctx())
                        && app.solid_preselection()
                    {
                        ui.menu_button(app.t("Solid Tools", "实体工具"), |ui| {
                            for op in SolidOperation::ALL {
                                app.menu_item(ui, Solid(op));
                            }
                        });
                    }
                    if !align {
                        app.context_texture_submenu(ui);
                    }
                    if app.can_flip_selection() {
                        ui.menu_button(app.t("Flip Along", "沿轴翻转"), |ui| {
                            for axis in [ModelAxis::X, ModelAxis::Y, ModelAxis::Z] {
                                app.menu_item(ui, FlipAlong(axis));
                            }
                        });
                    }
                }
            });
        });
    }

    // Keep texture pins with the face commands, including in short windows.
    fn context_texture_submenu(&mut self, ui: &mut Ui) {
        if self.texture_target_at_context() {
            let _texture = ui.menu_button(self.t("Texture", "纹理"), |ui| {
                self.menu_item(ui, TexturePosition);
            });
            #[cfg(any(test, feature = "qa-benchmark"))]
            if ui.clip_rect().contains(_texture.response.rect.center()) {
                ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-uv-submenu"), _texture.response.rect.center()));
            }
        }
    }

    fn can_expand_selection(&self, expansion: SelectionExpansion) -> bool {
        if self.is_native() {
            if expansion == SelectionExpansion::Definition
                && (self.edit_instances.is_some() || !self.hidden_selection.is_empty())
            {
                return false;
            }
            if !self.local_selection()
                && matches!(
                    expansion,
                    SelectionExpansion::Layer
                        | SelectionExpansion::Definition
                        | SelectionExpansion::Material
                )
            {
                return self.hidden_selection.is_empty()
                    && self.outliner_groups.iter().any(|g| {
                        self.selected.contains(&g.id)
                            && match expansion {
                                SelectionExpansion::Definition => g.definition.is_some(),
                                SelectionExpansion::Material => g.material.is_some(),
                                _ => true,
                            }
                    });
            }
            return self
                .part_selection
                .as_ref()
                .is_some_and(|part| match expansion {
                    SelectionExpansion::Connected => true,
                    SelectionExpansion::BoundingEdges => part.parts().any(|p| !p.faces.is_empty()),
                    SelectionExpansion::Material => part.parts().any(|p| {
                        !p.faces.is_empty()
                            || p.closed()
                                && self
                                    .objects
                                    .iter()
                                    .any(|o| o.id == p.id && o.material.is_some())
                    }),
                    SelectionExpansion::Layer => {
                        part.parts().any(|p| p.has_geometry() || p.closed())
                    }
                    SelectionExpansion::Definition => part.parts().any(|p| {
                        p.closed()
                            && self
                                .outliner_groups
                                .iter()
                                .any(|g| g.id == p.id && g.definition.is_some())
                    }),
                });
        }
        let objects = || {
            self.objects
                .iter()
                .filter(|obj| self.selected.contains(&obj.id))
        };
        let face = || objects().any(|obj| obj.kind == "face");
        let picked_group = || {
            self.outliner_groups
                .iter()
                .filter(|group| self.selected.contains(&group.id))
        };
        match expansion {
            SelectionExpansion::Connected => {
                face() || self.selected.iter().any(|id| self.editable_edges.contains(id))
            }
            SelectionExpansion::BoundingEdges => face(),
            SelectionExpansion::Material => face() || picked_group().any(|group| group.painted),
            SelectionExpansion::Layer => !self.selected.is_empty(),
            SelectionExpansion::Definition => picked_group().any(|group| group.component),
        }
    }

    pub(super) fn selection_menu(&mut self, ui: &mut Ui, only_enabled: bool) {
        self.selection_submenu(ui, only_enabled, false);
    }

    fn selection_submenu(&mut self, ui: &mut Ui, only_enabled: bool, include_invert: bool) {
        let actions = include_invert.then_some(InvertSelection).into_iter()
            .chain(SELECTION_EXPANSIONS.iter().copied());
        if only_enabled && !actions.clone().any(|action| self.enabled(action, ui.ctx())) {
            return;
        }
        ui.menu_button(self.t("Select", "选择"), |ui| {
            ui.set_width(256.0);
            for action in actions {
                if !only_enabled || self.enabled(action, ui.ctx()) {
                    self.menu_item(ui, action);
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
            let composing = self.command_composing;
            let ime_events = ctx.input(|input| {
                let mut changed = false;
                for event in &input.events {
                    if let egui::Event::Ime(event) = event {
                        changed = true;
                        match event {
                            egui::ImeEvent::Preedit(text) => {
                                self.command_composing = !text.is_empty()
                            }
                            egui::ImeEvent::Commit(_) | egui::ImeEvent::Disabled => {
                                self.command_composing = false
                            }
                            egui::ImeEvent::Enabled => {}
                        }
                    }
                }
                changed
            });
            let ime = composing || self.command_composing || ime_events;
            let search_id = ui.id().with("command-query");
            let typing = ctx.memory(|memory| memory.has_focus(search_id));
            let step = if typing && !ime {
                ctx.input_mut(|input| {
                    let down = input.consume_key(Modifiers::NONE, Key::ArrowDown);
                    let up = input.consume_key(Modifiers::NONE, Key::ArrowUp);
                    i32::from(down) - i32::from(up)
                })
            } else {
                0
            };
            let search = ui
                .horizontal(|ui| {
                    let clear = egui::Vec2::splat(36.0);
                    let size = (ui.available_width() - ui.spacing().item_spacing.x - clear.x).max(1.);
                    let mut field = ui.add_sized(
                        [size, 36.0],
                        chrome::dialog_input(
                            egui::TextEdit::singleline(&mut self.command_search)
                                .id(search_id)
                                .hint_text(hint),
                        ),
                    );
                    if ui
                        .add_enabled(!self.command_search.is_empty(), egui::Button::new("×").min_size(clear))
                        .on_hover_text(self.t("Clear search", "清空搜索"))
                        .clicked()
                    {
                        self.command_search.clear();
                        field.mark_changed();
                        field.request_focus();
                    }
                    field
                })
                .inner;
            let opening = std::mem::take(&mut self.focus_commands);
            if opening {
                search.request_focus();
            }
            let query_changed = search.changed();
            if query_changed {
                self.command_choice = 0;
            }
            let query = self.command_search.trim().to_lowercase();
            let mut candidates = Vec::new();
            let mut translated = Vec::new();
            let mut binding = None;
            for action in actions().filter(|a| *a != Search && a.visible(self)) {
                let (en, zh) = action.labels(self);
                let label = self.t(en, zh);
                let shortcut = self.shortcuts.label(action, ctx);
                let mut other_language = false;
                if query.split_whitespace().all(|term| {
                    if label.to_lowercase().contains(term)
                        || shortcut.to_lowercase().contains(term)
                        // A group query must never activate the image command.
                        || (action == Explode && matches!(zh, "炸开组" | "炸开多个组")
                            && matches!(term, "炸开组" | "爆炸组"))
                        || (action == SheetComposer && ["sheet composer", "图纸编排", "打印布局"]
                            .iter().any(|alias| alias.contains(term))) {
                        return true;
                    }
                    other_language = true;
                    self.t(zh, en).to_lowercase().contains(term)
                        || action.search_aliases().contains(term)
                }) {
                    let row = (action, label, shortcut, self.enabled(action, ctx));
                    if super::shortcuts::exact_shortcut(&row.2, &query) {
                        binding = Some(action);
                        candidates.insert(0, row);
                    } else if other_language {
                        translated.push(row);
                    } else {
                        candidates.push(row);
                    }
                }
            }
            // Prefer an exact binding over substrings like the M in FORMO.
            // Keep secondary-language matches after the localized results.
            candidates.append(&mut translated);
            // An unavailable binding must not redirect Enter to a different command.
            let mut choices = candidates.iter().filter(|item| item.3 || binding == Some(item.0));
            let count = choices.clone().count();
            self.command_choice = self.command_choice.min(count.saturating_sub(1));
            if step != 0 && count > 0 {
                self.command_choice =
                    (self.command_choice as i32 + step).rem_euclid(count as i32) as usize;
            }
            let choice = choices.nth(self.command_choice).map(|row| (row.0, row.3));
            let activate = !ime
                && (search.has_focus() || typing && search.lost_focus())
                && ctx.input(|input| input.key_pressed(Key::Enter));
            if activate {
                if let Some((action, true)) = choice {
                    picked = Some(action);
                } else {
                    search.request_focus();
                }
            }
            ui.add_space(6.0);
            let list_height = chrome::menu_list_height(
                (ctx.content_rect().height() * 0.45).min(390.0).min(chrome::dialog_body_height(ctx)),
            );
            if candidates.is_empty() {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), list_height),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.colored_label(
                            chrome::colors(ui).muted,
                            self.t("No matching commands.", "没有匹配的命令。"),
                        );
                    },
                );
                return;
            }
            let mut list = egui::ScrollArea::vertical()
                .min_scrolled_height(list_height)
                .max_height(list_height)
                .auto_shrink([false, false]);
            if opening || query_changed {
                list = list.vertical_scroll_offset(0.);
            }
            list.show(ui, |ui| {
                chrome::menu_style(ui.style_mut());
                for (action, label, shortcut, enabled) in candidates {
                    let cursor = typing && choice == Some((action, enabled));
                    let row = chrome::menu_row(ui, label, &shortcut, cursor, enabled);
                    #[cfg(not(target_arch = "wasm32"))]
                    if !enabled && matches!(action, MakeUnique | Explode) {
                        self.explain_disabled(action, &row);
                    }
                    if row.gained_focus() || cursor && (step != 0 || query_changed) {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        picked = Some(action);
                    }
                }
            });
        });
        if (result.should_close() && !self.command_composing) || picked.is_some() {
            self.tools_open = false;
            if let Some(id) = self.command_return_focus.take() {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
        }
        if let Some(action) = picked {
            self.run(ctx, action);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn confirm_layer_folder_removal(&mut self, _ctx: &Context, name: String) {
        if self.is_native()
            && !self.busy
            && self.edit_path.is_empty()
            && self.layer_folders.iter().any(|f| f.name == name)
            && let (Some(session), Some(base)) = (&self.session, self.modeling.revision())
        {
            self.dialog = Some(Dialog::RemoveLayerFolder {
                session: session.clone(),
                base: base.to_owned(),
                name,
            });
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
        let origin = match &dialog {
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::Remove(state) => state.hover_origin(),
            _ => None,
        };
        let result = chrome::action_modal(ctx, origin, |ui| match &mut dialog {
            Dialog::Name {
                target,
                text,
                focus,
            } => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    // A name editor can outlive the selection that opened it.
                    let current = match target {
                        NameTarget::NewAssignedLayer(rows) => rows.current(self, ctx, Action::AssignLayer),
                        NameTarget::Object(rows) => rows.current(self, ctx, Action::Rename),
                        NameTarget::PictureComponent(picks) => self.reference_selection() == picks.as_slice()
                            && self.enabled(Action::MakeComponent, ctx),
                        NameTarget::LocalComponent { rows, from_owners, part } => {
                            rows.current(self, ctx, Action::MakeComponent)
                                && if *from_owners {
                                    self.part_selection.is_none()
                                } else {
                                    self.part_selection.as_ref()
                                        .is_some_and(|p| std::sync::Arc::ptr_eq(p, part))
                                }
                        }
                        NameTarget::Component(rows) => {
                            !self.component_from_parts()
                                && rows.current(self, ctx, Action::MakeComponent)
                        }
                        _ => true,
                    };
                    if !current {
                        finished = true;
                        return;
                    }
                }
                ui.set_width(chrome::dialog_width(ctx, 368.0));
                let (en, zh) = target.title();
                chrome::dialog_title(ui, self.t(en, zh));
                #[cfg(not(target_arch = "wasm32"))]
                if matches!(target, NameTarget::Component(_) | NameTarget::LocalComponent { .. })
                    && self.geometry_with_project_rows()
                {
                    ui.label(if self.has_selected_annotations() {
                        self.t(
                            "Annotations and guides stay outside the component.",
                            "标注和辅助对象保留在原位，不放入组件。",
                        )
                    } else {
                        self.t(
                            "Guides stay in place, outside the component.",
                            "辅助对象保留在原位，不放入组件。",
                        )
                    });
                }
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
                let duplicate = match target {
                    NameTarget::NewLayer | NameTarget::NewAssignedLayer(_) => self.layers.iter().any(|layer| layer.name == name),
                    NameTarget::Layer(_) => self.layers.iter().any(|layer| layer.name == name),
                    NameTarget::NewScene(_) => self.views.iter().any(|view| view.name == name),
                    NameTarget::Scene(current) => self
                        .views
                        .iter()
                        .any(|view| view.name == name && view.id != *current),
                    NameTarget::NewSceneFolder(_) => self
                        .scene_browser
                        .folders
                        .iter()
                        .any(|folder| folder.name == name),
                    NameTarget::SceneFolder(current) => self
                        .scene_browser
                        .folders
                        .iter()
                        .any(|folder| folder.name == name && folder.name != *current),
                    NameTarget::Object(_) | NameTarget::Component(_) => false,
                    #[cfg(not(target_arch = "wasm32"))]
                    NameTarget::PictureComponent(_) | NameTarget::LocalComponent { .. } => false,
                };
                let unchanged = matches!(target, NameTarget::Layer(current) if current == name)
                    || matches!(target, NameTarget::Object(rows)
                        if self.objects.iter().any(|o| rows.ids.first() == Some(&o.id) && o.name == name));
                let limited_name = matches!(target, NameTarget::Object(_));
                #[cfg(not(target_arch = "wasm32"))]
                let limited_name = limited_name
                    || matches!(target, NameTarget::LocalComponent { rows, .. } if !rows.parent.is_empty());
                let invalid_name = self.is_native() && limited_name
                    && (name.chars().count() > 120 || name.chars().any(char::is_control));
                let valid = !name.is_empty() && !duplicate && !unchanged && !invalid_name;
                if !valid && !just_opened && !unchanged {
                    ui.colored_label(
                        chrome::colors(ui).error,
                        if invalid_name {
                            self.t("Use up to 120 printable characters.", "名称最多可用 120 个可打印字符。")
                        } else if duplicate {
                            self.t("This name is already in use.", "此名称已被使用。")
                        } else {
                            self.t("Enter a name.", "请输入名称。")
                        },
                    );
                }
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
                            NameTarget::Object(rows) => {
                                json!({"op":"object_rename", "id":rows.ids.first(), "name":name})
                            }
                            NameTarget::Component(rows) => {
                                json!({"op":"component_make", "ids":rows.ids, "name":name})
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            NameTarget::PictureComponent(_) => {
                                self.group_reference(ctx, Some(name.to_owned()));
                                finished = true;
                                return;
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            NameTarget::LocalComponent { rows, part, .. } => {
                                // Scoped edits keep every picked row in one step.
                                // The root's alias sequence cannot address a member.
                                if rows.parent.is_empty() && part.others.is_empty() {
                                    json!({"op":"component_make","id":part.id,"elements":part.elements(),"name":name})
                                } else {
                                    json!({"op":"component_make","parts":part.by_owner(),"name":name})
                                }
                            }
                            NameTarget::NewLayer => {
                                let mut command = json!({"op":"layer_add", "name":name});
                                if let Some(folder) = self.new_layer_parent() {
                                    command["folder"] = json!(folder);
                                }
                                #[cfg(not(target_arch = "wasm32"))]
                                if self.is_native() && self.layer_order.hide_in_existing_scenes {
                                    command["hide_in_existing_scenes"] = json!(true);
                                }
                                command
                            }
                            NameTarget::NewAssignedLayer(rows) =>
                                json!({"op":"object_layer","ids":rows.ids,"layer":name,"create":true}),
                            NameTarget::Layer(layer) => {
                                json!({"op":"layer_rename", "layer":layer, "name":name})
                            }
                            NameTarget::NewScene(folder) => {
                                json!({"op":"scene_add", "name":name, "folder":folder, "camera":self.viewport.camera_pose()})
                            }
                            NameTarget::Scene(id) => {
                                json!({"op":"scene_rename", "id":id, "name":name})
                            }
                            NameTarget::NewSceneFolder(parent) => {
                                self.scene_browser.choose_folder(name);
                                json!({"op":"scene_folder_add", "name":name, "parent":parent})
                            }
                            NameTarget::SceneFolder(folder) => {
                                self.scene_browser.choose_folder(name);
                                json!({"op":"scene_folder_rename", "name":name, "folder":folder})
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
            Dialog::BatchRename((rows, draft)) => {
                finished = !rows.current(self, ctx, Action::RenameSelection) || self.batch_rename_form(ui, draft);
            }
            Dialog::AssignLayer(rows) => {
                if !rows.current(self, ctx, Action::AssignLayer) {
                    finished = true;
                    return;
                }
                ui.set_width(chrome::dialog_width(ctx, 368.0));
                chrome::dialog_title(ui, self.t("Move to Layer", "移入图层"));
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        chrome::menu_style(ui.style_mut());
                        if self.is_native() {
                            let add = chrome::menu_row(ui, self.t("New Layer…","新建图层…"), "", false, true);
                            #[cfg(any(test,feature="qa-benchmark"))]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-assign-new"),add.rect.center()));
                            if add.clicked() {
                                self.name_dialog(NameTarget::NewAssignedLayer(rows.clone()),self.unique_layer_name());
                                finished=true;
                                return;
                            }
                            ui.separator();
                        }
                        for layer in &self.layers {
                            let enabled = layer.visible && !layer.locked;
                            let item = chrome::menu_row(ui, &layer.name, "", false, enabled);
                            #[cfg(any(test,feature="qa-benchmark"))]
                            if enabled && ui.is_rect_visible(item.rect) {
                                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(format!("qa-assign-{}",layer.name)),item.rect.center()));
                            }
                            if item.clicked() {
                                let command =
                                    json!({"op":"object_layer", "ids":rows.ids, "layer":layer.name});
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
            #[cfg(not(target_arch = "wasm32"))]
            state @ Dialog::RemoveLayer { .. } => {
                finished = self.layer_removal_form(ui, state);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::RemoveLayerFolder { session, base, name } => {
                let current = self.session.as_deref() == Some(session.as_str())
                    && self.modeling.revision() == Some(base.as_str())
                    && self.edit_path.is_empty()
                    && !self.busy;
                ui.set_width(chrome::dialog_width(ctx, 368.0));
                chrome::dialog_title(ui, self.t("Delete this layer folder?", "删除这个图层文件夹？"));
                ui.label(name.as_str());
                ui.label(if current {
                    self.t(
                        "Layers and subfolders move up one level. All geometry is kept.",
                        "其中的图层和子文件夹会上移一级，所有几何体都会保留。",
                    )
                } else {
                    self.t("The document changed. Review the folder again.", "文档已更改，请重新选择文件夹。")
                });
                chrome::dialog_actions(ui, |ui| {
                    if ui.add_enabled(current, chrome::dialog_primary(self.t("Delete Folder", "删除文件夹"))).clicked() {
                        self.native_snapshot(
                            ui.ctx(),
                            crate::native::Job::ConfirmedLayerFolder {
                                session: session.clone(),
                                base: base.clone(),
                                name: name.clone(),
                            },
                            Update::Edited { select_result: false, line: false },
                        );
                        finished = true;
                    }
                    finished |= ui.add(chrome::dialog_secondary(self.t("Cancel", "取消"))).clicked();
                });
            }
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::RemoveScene {
                session,
                base,
                name,
                id,
            } => finished = self.scene_removal_form(ui, session, base, name, id.as_deref()),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::Remove(selection) => finished = self.removal_form(ui, selection),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::RemoveGuides(selection) => finished = self.guide_removal_form(ui, selection),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ReplaceArray(state) => finished = self.array_replacement_form(ui, state),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ReplaceSolids(state) => finished = self.solid_confirmation_form(ui, state),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::Rail(editor) => finished = self.rail_editor(ui, editor),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::InsertModel(state) => finished = self.insert_model_dialog(ui, state),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ScaleFigure(gallery) => finished = self.figure_dialog(ui,gallery),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ReviewReference(pick, decision) => finished = self.review_reference_form(ui, pick, *decision),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ReferenceProperty { field, pick, text, focus } => {
                finished = self.reference_property_form(ui, *field, pick, text, focus);
            }
            Dialog::Shortcuts => self.shortcut_editor(ui, &mut finished),
        });
        if !finished && !result.should_close() {
            self.dialog = Some(dialog);
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            if let Dialog::Remove(state) = &dialog {
                self.cancel_hover_removal(state);
            }
        }
    }

    pub(super) fn show_scene(&mut self, ctx: &Context, id: &str) {
        if self.is_native() && (self.viewport.locked || !self.edit_path.is_empty()) {
            self.error = Some(
                self.t(
                    "Unlock the view and leave group editing before switching scenes.",
                    "切换场景前请解锁视图并退出组编辑。",
                )
                .into(),
            );
            return;
        }
        if !self.try_animate_scene(ctx, id) {
            self.command(ctx, json!({"op":"scene_show", "id":id}), Update::SceneShown);
        }
    }
}
