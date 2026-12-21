use eframe::egui::{self, Context, Key, KeyboardShortcut, Modifiers, Ui};
use serde_json::json;

use super::{DocumentAction, Gesture, Tool, Update, Workbench, batch_rename::BatchRename};
use super::solid_tools::Operation as SolidOperation;
#[cfg(not(target_arch = "wasm32"))]
use super::walkthrough::Mode as WalkMode;
use crate::{
    api::SaveMode,
    chrome,
    viewport::{CubeFace, ModelAxis, View},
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
            Self::Annotations => ("Section & Annotations", "截面与标注"),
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
pub(super) enum NameTarget {
    Object(String),
    Component(Vec<String>),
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
            Self::NewLayer => ("New Layer", "新建图层"),
            Self::Layer(_) => ("Rename Layer", "重命名图层"),
            Self::NewScene(_) => ("New Scene", "新建场景"),
            Self::Scene(_) => ("Rename Scene", "重命名场景"),
            Self::NewSceneFolder(_) => ("New Scene Folder", "新建场景文件夹"),
            Self::SceneFolder(_) => ("Rename Scene Folder", "重命名场景文件夹"),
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
    #[cfg(not(target_arch = "wasm32"))]
    Remove(super::native_removal::Confirmation),
    BatchRename(BatchRename),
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
    Lock,
    Unlock,
    SoftenEdges,
    HardenEdges,
    Standard(CubeFace),
    Isometric,
    ToggleProjection,
    Perspective,
    Parallel,
    CameraSettings,
    #[cfg(not(target_arch = "wasm32"))]
    Walkthrough(WalkMode),
    LockView,
    ExpandView,
    FitModel,
    FitSelection,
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
    Lock,
    Unlock,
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
    Parallel,
    CameraSettings,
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
];
const DRAW: &[Action] = &[
    Tool(super::Tool::Line),
    Tool(super::Tool::Freehand),
    Tool(super::Tool::Rectangle),
    Tool(super::Tool::RotatedRectangle),
    Tool(super::Tool::Circle),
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
    RenameSelection,
    EditSolidText,
    SoftenEdges,
    HardenEdges,
    Cut,
    Copy,
    Paste,
    PasteInPlace,
    InvertSelection,
    JoinSegments,
    Delete,
    FitSelection,
];

impl Action {
    pub(super) fn label(self, app: &Workbench) -> &'static str {
        let (en, zh) = match self {
            New => ("New", "新建"),
            Open => ("Open Project…", "打开工程…"),
            ImportObj => ("Import OBJ…", "导入 OBJ…"),
            ImportDxf => ("Import DXF…", "导入 DXF…"),
            ImportStl => ("Import STL…", "导入 STL…"),
            ImportGlb => ("Import GLB…", "导入 GLB…"),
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
            Dimension => ("Place Dimension", "添加尺寸标注"),
            TextLabel => ("Place Text Label", "添加文字标注"),
            NewSolidText => ("3D Text…", "立体文字…"),
            EditSolidText => ("Edit 3D Text…", "编辑立体文字…"),
            Present => ("Presentation", "演示"),
            CopyPath => ("Copy Saved File Path", "复制已保存文件路径"),
            ExportImage => ("Export Image…", "导出图像…"),
            ExportViewSvg => ("Export View as SVG…", "导出视图为 SVG…"),
            ExportViewDxf => ("Export View as DXF…", "导出视图为 DXF…"),
            ExportModel => ("Export 3D Model…", "导出 3D 模型…"),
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
            Explode => ("Explode Group", "炸开组"),
            EnterGroup => ("Enter Group", "进入组"),
            LeaveGroup => ("Exit Group", "退出组"),
            Rename => ("Rename Object…", "重命名对象…"),
            RenameSelection => ("Rename Selection…", "批量改名…"),
            AssignLayer => ("Move to Layer…", "移入图层…"),
            Hide => ("Hide Selection", "隐藏选区"),
            Show => ("Show Object", "显示对象"),
            Lock => ("Lock Group", "锁定组"),
            Unlock => ("Unlock Group", "解锁组"),
            SoftenEdges => ("Soften Edges", "柔化边线"),
            HardenEdges => ("Harden Edges", "硬化边线"),
            Standard(side) => {
                let (_, en, zh, _) = side.properties();
                (en, zh)
            }
            Isometric => ("Isometric", "等轴测"),
            ToggleProjection => ("Toggle Perspective / Parallel", "切换透视与平行投影"),
            Perspective => ("Perspective Projection", "透视投影"),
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
            MoveElement => ("Move Vertex, Edge or Face", "联动移动点、边或面"),
            FillLoops => ("Form Face from Closed Edges", "闭合边线成面"),
            PreciseScale => ("Precise Scale…", "精确缩放…"),
            FollowMe => ("Follow Me", "路径跟随"),
            FlipAlong(ModelAxis::X) => ("Flip Along X", "沿 X 轴翻转"),
            FlipAlong(ModelAxis::Y) => ("Flip Along Y", "沿 Y 轴翻转"),
            FlipAlong(ModelAxis::Z) => ("Flip Along Z", "沿 Z 轴翻转"),
            SolidTools => ("Solid Tools", "实体工具"),
            Solid(operation) => operation.label(),
            Tool(tool) => return tool.label(app.chinese),
            ShowPanel(panel) => match panel {
                Panel::Structure => ("Structure Panel", "结构面板"),
                Panel::Layers => ("Layers Panel", "图层面板"),
                Panel::Scenes => ("Scenes Panel", "场景面板"),
                Panel::Display => ("Display Panel", "显示面板"),
                Panel::Styles => Panel::Styles.label(),
                Panel::Components => ("Component Library", "组件库"),
                Panel::Parts => ("Parts Panel", "零件面板"),
                Panel::Annotations => ("Section & Annotations", "截面与标注"),
                Panel::Drawing => Panel::Drawing.label(),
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
            Shortcuts => ("Keyboard Shortcuts", "快捷键表"),
            About => ("About FORMO…", "关于 FORMO…"),
            Documentation => ("Documentation", "文档"),
            ReleaseNotes => ("Release Notes", "更新说明"),
        };
        app.t(en, zh)
    }

    fn supported(self) -> bool {
        !(cfg!(target_arch = "wasm32")
            && matches!(
                self,
                SaveAs | Close | CloseProject | RecoverProjects | CopyPath | ExportVideo | ImportStl | ImportGlb
            ))
    }

    fn visible(self, app: &Workbench) -> bool {
        // The independent host cannot present service-only commands as
        // available. Menus, keyboard shortcuts and search share this gate.
        if matches!(self, MoveElement | FillLoops) {
            return app.is_native();
        }
        if app.is_native() {
            #[cfg(not(target_arch = "wasm32"))]
            if self == ModelRecipe {
                return true;
            }
            use super::Tool as T;
            return matches!(self,
                New | Open | Save | SaveAs | Demo | Close | CloseProject | RecoverProjects
                | CopyPath | Undo | Redo | SelectAll | InvertSelection | SelectNone
                | MakeGroup | Explode | MakeComponent | MakeUnique | Rename | RenameSelection | AssignLayer | Delete
                | Hide | Show | Lock | Unlock | Standard(_) | Isometric | ToggleProjection
                | Perspective | Parallel | LockView | ExpandView | FitModel | FitSelection
                | CameraSettings | TogglePanel | FindObject | NewLayer | MaterialLibrary | Search | About
                | ShowPanel(Panel::Structure | Panel::Layers | Panel::Display)
                | Tool(T::Select | T::Line | T::Rectangle | T::Extrude | T::Offset | T::Move | T::Rotate | T::Scale
                    | T::Paint | T::Orbit | T::Pan | T::Zoom | T::ZoomWindow)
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
        self.begin_selection_change();
        let old = std::mem::take(&mut self.selected);
        let excluded = invert.then(|| old.iter().collect::<std::collections::HashSet<_>>());
        self.selected = self.objects.iter().filter(|obj| obj.editable).map(|obj| &obj.id)
            .chain(&self.editable_edges)
            .filter(|id| excluded.as_ref().is_none_or(|excluded| !excluded.contains(id)))
            .cloned().collect();
        self.hidden_selection.clear();
    }

    fn focused_object(&self) -> Option<&crate::api::Object> {
        self.focused_object
            .as_ref()
            .and_then(|id| self.objects.iter().find(|obj| &obj.id == id))
    }

    pub(super) fn enabled(&self, action: Action, _ctx: &Context) -> bool {
        if !action.visible(self) {
            return false;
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
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(_) => !self.viewport.locked && self.viewport.has_rect(),
            Standard(_) | Isometric | ToggleProjection | Perspective | Parallel | CameraSettings | FitModel | FitSelection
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
                self.delivery.video_available && !self.delivery.busy && self.views.len() > 1
            }
            Undo if self.texture_position.open() => self.texture_position.can_undo(),
            Undo => self.can_undo || self.gesture.drawing_line(),
            Redo if self.texture_position.open() => false,
            Redo => self.can_redo,
            RepeatLast => self.last_repeatable.is_some_and(|last| self.enabled(last, _ctx)),
            Paste | PasteInPlace => self.can_paste,
            Cut | Copy | Delete | Hide | FitSelection => !self.selected.is_empty(),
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
            EnterGroup | Rename => self.selected.len() == 1 && group(&self.selected[0]),
            Tool(super::Tool::ChangeAxes) => self.selected.len() == 1 && group(&self.selected[0]),
            RenameSelection => self.rename_rows().nth(1).is_some(),
            EditSolidText => self.solid_text_target().is_some(),
            LeaveGroup => !self.edit_path.is_empty(),
            #[cfg(not(target_arch = "wasm32"))]
            MakeGroup if self.is_native() => {
                self.hidden_selection.is_empty()
                    && (1..=formo_api::MAX_GROUP_MEMBERS).contains(&self.selected.len())
            }
            Explode if self.is_native() => {
                self.hidden_selection.is_empty()
                    && self.selected.len() == 1
                    && self.outliner_groups.iter().any(|g| {
                        g.parent.as_deref() == Some(self.selected[0].as_str())
                    })
            }
            MakeGroup => {
                self.can_group
                    && !self.selected.is_empty()
                    && !(self.selected.len() == 1 && group(&self.selected[0]))
            }
            MakeComponent => self.can_make_component(),
            MakeUnique | ReplaceComponent => !self.component_targets().is_empty(),
            SplitComponent => self.split_component_target().is_some(),
            Explode => self.can_group && groups(),
            Lock => groups(),
            Show => {
                !self.hidden_selection.is_empty()
                    || self.focused_object().is_some_and(|obj| obj.hidden)
            }
            Unlock => self.focused_object().is_some_and(|obj| obj.locked),
            SoftenEdges => self.can_adjust_edges(true),
            HardenEdges => self.can_adjust_edges(false),
            AssignLayer => !self.selected.is_empty() && !self.layers.is_empty(),
            PreciseScale => self.precise_scale_target().is_some(),
            FlipAlong(_) | Tool(super::Tool::Flip) => self.can_flip_selection(),
            SolidTools | Solid(_) => self.solid_tools.available && self.can_group,
            TexturePosition => self.texture_target().is_some() && !self.texture_position.open(),
            NewScene => self.viewport.has_rect(),
            _ => true,
        }
    }

    pub(super) fn run(&mut self, ctx: &Context, action: Action) {
        if !self.enabled(action, ctx) {
            return;
        }
        if self.follow_me.is_some()
            && !matches!(action, Standard(_) | Isometric | ToggleProjection | Perspective | Parallel | FitModel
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
            ImportImage => self.choose_reference_image(ctx),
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
            Dimension => self.start_annotation(super::annotations::AnnotationTool::Dimension, ctx),
            TextLabel => self.start_annotation(super::annotations::AnnotationTool::Text, ctx),
            NewSolidText => self.open_solid_text(ctx, None),
            EditSolidText => {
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
            Redo => self.edit_gesture(ctx, json!({"op":"redo"}), Gesture::Idle),
            RepeatLast => {
                if let Some(last) = self.last_repeatable {
                    self.run(ctx, last);
                }
            }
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
            MakeComponent => self.open_make_component(),
            MakeUnique => {
                let ids = self.component_targets();
                self.edit(ctx, json!({"op":"component_unique", "ids":ids}));
            }
            ReplaceComponent => self.open_component_replacement(ctx),
            SplitComponent => {
                if let Some(id) = self.split_component_target() {
                    self.edit(ctx, json!({"op":"component_split", "ids":[id]}));
                }
            }
            ExpandSelection(expansion) => self.command(
                ctx,
                json!({"op":"selection_expand", "ids":self.selected, "mode":expansion.command()}),
                Update::Selection,
            ),
            Delete if self.sheets_active() => self.remove_sheet_item(ctx),
            #[cfg(not(target_arch = "wasm32"))]
            Delete if self.is_native() => self.request_removal(),
            MakeGroup if self.is_native() => {
                self.edit(ctx, json!({"op":"make_group","ids":self.selected,"name":self.t("Group", "组")}));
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
            SoftenEdges | HardenEdges => self.edit(
                ctx,
                json!({"op":"edge_soften", "ids":self.selected, "soft":action == SoftenEdges}),
            ),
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
            RenameSelection => {
                self.dialog = Some(Dialog::BatchRename(BatchRename::new(self.rename_rows())));
            }
            AssignLayer => self.dialog = Some(Dialog::AssignLayer(self.selected.clone())),
            Standard(side) => self.viewport.set_view(View::Standard(side)),
            Isometric => self.viewport.set_isometric(),
            ToggleProjection => self.viewport.set_projection(!self.viewport.perspective()),
            Perspective | Parallel => self.viewport.set_projection(action == Perspective),
            CameraSettings => self.open_camera_settings(),
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(mode) => self.open_walkthrough(mode),
            LockView => {
                self.viewport.toggle_view_lock();
                self.mark_document_changed();
            }
            ExpandView => self.expand_active_view(),
            FitModel => self.viewport.fit(),
            FitSelection => self.viewport.fit_selection(&self.selected),
            MoveElement => {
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
                    self.cancel_component_replacement();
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
                | SoftenEdges | HardenEdges if self.busy => self.pending_repeatable = Some(action),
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

    pub(super) fn menu_item(&mut self, ui: &mut Ui, action: Action) {
        if !action.visible(self) {
            return;
        }
        let checked = match action {
            LockView => self.viewport.locked,
            #[cfg(not(target_arch = "wasm32"))]
            Walkthrough(mode) => self.walkthrough.active(mode),
            Perspective => self.viewport.perspective(),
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
        if chrome::menu_row(ui, action.label(self), &shortcut, checked, enabled).clicked() {
            ui.close();
            self.run(ui.ctx(), action);
        }
    }

    pub(super) fn tools_menu(&mut self, ui: &mut Ui, width: f32) {
        let button = self.command_dropdown(ui, "toolbox", self.t("Toolbox", "工具箱"), width, true);
        chrome::menu(&button).show(|ui| {
            ui.set_min_width(236.0);
            self.menu_item(ui, Search);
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
                ui.set_width(if self.chinese { 310.0 } else { 362.0 });
                egui::ScrollArea::vertical()
                    .id_salt(("main-menu", en))
                    .auto_shrink([false, true])
                    .max_height(chrome::menu_list_height(ui.ctx().content_rect().height() - 48.0))
                    .show(ui, |ui| {
                        if group == CAMERA {
                            ui.menu_button(self.t("Standard Views", "标准视图"), |ui| {
                                ui.set_width(218.0);
                                self.menu_item(ui, Isometric);
                                for side in CubeFace::ALL {
                                    self.menu_item(ui, Standard(side));
                                }
                            });
                            ui.separator();
                        }
                        for &action in group {
                            self.menu_item(ui, action);
                            if action == SelectNone {
                                self.selection_menu(ui, false);
                            }
                        }
                    });
            });
        }
    }

    pub(super) fn viewport_menu(
        &mut self,
        response: &egui::Response,
        target: Option<String>,
        texture_context: Option<super::texture_position::TextureContext>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.walkthrough.open() {
            return;
        }
        if self.precise_scale.is_some() || self.solid_tools.is_open() || self.texture_position.open()
            || self.join_segments.open
        {
            return;
        }
        if response.secondary_clicked() && !self.busy && !self.tools_open && self.dialog.is_none() {
            if target.as_ref().is_none_or(|id| !self.selected.contains(id)) {
                self.select_picked_entity(target, Modifiers::NONE);
            }
            self.group_click = None;
            self.texture_position.context = texture_context;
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
            if self.last_repeatable.is_some() {
                self.menu_item(ui, RepeatLast);
            }
            if self.selected.is_empty() {
                if !self.edit_path.is_empty() {
                    self.menu_item(ui, LeaveGroup);
                }
                self.menu_item(ui, Paste);
                self.menu_item(ui, PasteInPlace);
                self.menu_item(ui, SelectAll);
                if self.can_join_segments() {
                    self.menu_item(ui, JoinSegments);
                }
                self.menu_item(ui, FitModel);
            } else {
                for &action in CONTEXT {
                    if (action != LeaveGroup || !self.edit_path.is_empty())
                        && (!matches!(action, EnterGroup | Explode | Lock | Rename | RenameSelection | PreciseScale | SoftenEdges | HardenEdges)
                            || self.enabled(action, ui.ctx()))
                        && (!matches!(action, MakeComponent | MakeUnique | ReplaceComponent | SplitComponent | EditSolidText)
                            || self.enabled(action, ui.ctx()))
                    {
                        self.menu_item(ui, action);
                    }
                }
                self.selection_menu(ui, true);
                if self.texture_target_at_context() {
                    ui.menu_button(self.t("Texture", "纹理"), |ui| {
                        self.menu_item(ui, TexturePosition);
                    });
                }
                if self.can_flip_selection() {
                    ui.menu_button(self.t("Flip Along", "沿轴翻转"), |ui| {
                        for axis in [ModelAxis::X, ModelAxis::Y, ModelAxis::Z] {
                            self.menu_item(ui, FlipAlong(axis));
                        }
                    });
                }
            }
        });
    }

    fn can_expand_selection(&self, expansion: SelectionExpansion) -> bool {
        let objects = || self.objects.iter().filter(|obj| self.selected.contains(&obj.id));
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
        if only_enabled
            && !SELECTION_EXPANSIONS
                .iter()
                .any(|&action| self.enabled(action, ui.ctx()))
        {
            return;
        }
        ui.menu_button(self.t("Select", "选择"), |ui| {
            ui.set_width(256.0);
            for &action in SELECTION_EXPANSIONS {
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
                    let size = ui.available_width() - 41.0;
                    let field = ui.add_sized(
                        [size, 36.0],
                        chrome::dialog_input(
                            egui::TextEdit::singleline(&mut self.command_search)
                                .id(search_id)
                                .hint_text(hint),
                        ),
                    );
                    if ui
                        .add_enabled(!self.command_search.is_empty(), egui::Button::new("×"))
                        .on_hover_text(self.t("Clear search", "清空搜索"))
                        .clicked()
                    {
                        self.command_search.clear();
                        self.command_choice = 0;
                        field.request_focus();
                    }
                    field
                })
                .inner;
            if std::mem::take(&mut self.focus_commands) {
                search.request_focus();
            }
            if search.changed() {
                self.command_choice = 0;
            }
            let query_changed = search.changed();
            let query = self.command_search.trim().to_lowercase();
            let candidates = actions()
                .filter(|a| *a != Search && a.visible(self))
                .filter_map(|action| {
                    let label = action.label(self);
                    let shortcut = self.shortcuts.label(action, ctx);
                    let matches = query.split_whitespace().all(|term| {
                        label.to_lowercase().contains(term)
                            || shortcut.to_lowercase().contains(term)
                            || (action == SheetComposer && ["sheet composer", "图纸编排", "打印布局"]
                                .iter().any(|alias| alias.contains(term)))
                    });
                    matches.then_some((action, label, shortcut, self.enabled(action, ctx)))
                })
                .collect::<Vec<_>>();
            let count = candidates.iter().filter(|item| item.3).count();
            self.command_choice = self.command_choice.min(count.saturating_sub(1));
            if step != 0 && count > 0 {
                self.command_choice =
                    (self.command_choice as i32 + step).rem_euclid(count as i32) as usize;
            }
            let choice = candidates
                .iter()
                .filter(|item| item.3)
                .nth(self.command_choice)
                .map(|item| item.0);
            let activate = !ime
                && (search.has_focus() || typing && search.lost_focus())
                && ctx.input(|input| input.key_pressed(Key::Enter));
            if activate {
                picked = choice;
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
                    for (action, label, shortcut, enabled) in candidates {
                        let cursor = typing && choice == Some(action);
                        let row = chrome::menu_row(ui, label, &shortcut, false, enabled);
                        if cursor {
                            ui.painter().rect_stroke(
                                row.rect.shrink(1.0),
                                0,
                                (1.0_f32, chrome::LINE),
                                egui::StrokeKind::Inside,
                            );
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
                let duplicate = match target {
                    NameTarget::NewLayer => self.layers.iter().any(|layer| layer.name == name),
                    NameTarget::Layer(current) => self
                        .layers
                        .iter()
                        .any(|layer| layer.name == name && layer.name != *current),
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
                };
                let valid = !name.is_empty() && !duplicate;
                if !valid && !just_opened {
                    ui.colored_label(
                        chrome::MARKER,
                        if duplicate {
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
                            NameTarget::Object(id) => {
                                json!({"op":"object_rename", "id":id, "name":name})
                            }
                            NameTarget::Component(ids) => {
                                json!({"op":"component_make", "ids":ids, "name":name})
                            }
                            NameTarget::NewLayer => json!({"op":"layer_add", "name":name}),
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
            Dialog::BatchRename(draft) => {
                finished = self.batch_rename_form(ui, draft);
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
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::Remove(selection) => finished = self.removal_form(ui, selection),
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
