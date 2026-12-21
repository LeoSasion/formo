use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Context, FontId, Key, Layout, Rect, RichText, Stroke, Ui, UiBuilder, Vec2,
};
use eframe::egui_wgpu::RenderState;
use serde_json::{Value, json};

use crate::{
    api::{self, Event, Layer, Material, Object, SavedView, Snapshot, Update},
    chrome::{self, CANVAS, INK, Icons, LINE, MARKER, MUTED, PANEL, PAPER},
    viewport::{View, Viewport},
};

#[path = "tool_cursor.rs"]
mod tool_cursor;

#[path = "about.rs"]
mod about;
#[path = "actions.rs"]
mod actions;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native_removal.rs"]
mod native_removal;
#[path = "batch_rename.rs"]
mod batch_rename;
#[path = "annotations.rs"]
pub(crate) mod annotations;
#[path = "north.rs"]
mod north;
#[path = "reference_image.rs"]
mod reference_image;
#[path = "appearance.rs"]
pub(crate) mod appearance;
#[path = "bevel.rs"]
pub(crate) mod bevel;
#[path = "follow_me.rs"]
mod follow_me;
#[cfg(not(target_arch = "wasm32"))]
#[path = "bim.rs"]
mod bim;
#[cfg(not(target_arch = "wasm32"))]
#[path = "bim_delivery.rs"]
mod bim_delivery;
#[cfg(not(target_arch = "wasm32"))]
#[path = "blender.rs"]
mod blender;
#[path = "camera_settings.rs"]
pub(crate) mod camera_settings;
#[path = "components.rs"]
mod components;
#[path = "composition_guides.rs"]
pub(crate) mod composition_guides;
#[path = "delivery.rs"]
mod delivery;
#[path = "vector_export.rs"]
mod vector_export;
#[path = "drafting.rs"]
pub(crate) mod drafting;
#[path = "document_preferences.rs"]
mod document_preferences;
#[path = "entity_properties.rs"]
mod entity_properties;
#[cfg(not(target_arch = "wasm32"))]
#[path = "extensions.rs"]
mod extensions;
#[path = "imports.rs"]
mod imports;
#[path = "inspector.rs"]
mod inspector;
#[path = "join_segments.rs"]
pub(crate) mod join_segments;
#[path = "materials.rs"]
mod materials;
#[path = "modeling_tools.rs"]
mod modeling_tools;
#[path = "model_info.rs"]
mod model_info;
#[cfg(not(target_arch = "wasm32"))]
#[path = "local_mcp.rs"]
mod local_mcp;
#[cfg(not(target_arch = "wasm32"))]
#[path = "python_console.rs"]
mod python_console;
#[cfg(not(target_arch = "wasm32"))]
#[path = "assistant.rs"]
mod assistant;
#[cfg(windows)]
#[path = "ndof.rs"]
mod ndof;
#[cfg(windows)]
#[path = "photo_match.rs"]
pub(crate) mod photo_match;
#[path = "presentation.rs"]
mod presentation;
#[path = "precise_scale.rs"]
mod precise_scale;
#[cfg(not(target_arch = "wasm32"))]
#[path = "project_store.rs"]
mod project_store;
#[cfg(not(target_arch = "wasm32"))]
#[path = "projects.rs"]
mod projects;
#[path = "scene_browser.rs"]
mod scene_browser;
#[path = "sheets.rs"]
pub(crate) mod sheets;
#[path = "shortcuts.rs"]
mod shortcuts;
#[path = "solid_tools.rs"]
mod solid_tools;
#[path = "solid_text.rs"]
mod solid_text;
#[cfg(not(target_arch = "wasm32"))]
#[path = "solid_inspector.rs"]
mod solid_inspector;
#[path = "texture_position.rs"]
pub(crate) mod texture_position;
#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain.rs"]
pub(crate) mod terrain;
#[cfg(not(target_arch = "wasm32"))]
#[path = "site.rs"]
pub(crate) mod site;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native_building.rs"]
mod native_building;
#[cfg(all(not(target_arch = "wasm32"), feature = "qa-benchmark", feature = "standalone"))]
#[path = "desktop_replay.rs"]
pub(crate) mod desktop_replay;
#[path = "units.rs"]
pub(crate) mod units;
#[path = "view_grid.rs"]
mod view_grid;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use view_grid::MAIN as PRIMARY_PANE;
#[cfg(not(target_arch = "wasm32"))]
#[path = "walkthrough.rs"]
mod walkthrough;
#[cfg(not(target_arch = "wasm32"))]
#[path = "workspaces.rs"]
mod workspaces;
use actions::{Action, Dialog, Panel};
use delivery::{Delivery, ExportKind};
use modeling_tools::{Gesture, TapeMode, Tool};

#[derive(Clone, Copy)]
enum DocumentAction {
    New,
    Open,
    Demo,
    Close,
    #[cfg(not(target_arch = "wasm32"))]
    CloseProject,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct DocumentStamp {
    history: u64,
    local: u64,
}

#[derive(Clone, Copy, Default)]
struct DocumentEdits {
    current: DocumentStamp,
    saved: DocumentStamp,
}

impl DocumentEdits {
    fn loaded(history: u64) -> Self {
        let state = DocumentStamp { history, local: 0 };
        Self {
            current: state,
            saved: state,
        }
    }

    fn dirty(&self) -> bool {
        self.current != self.saved
    }
}

pub struct Workbench {
    #[cfg(windows)]
    caption: crate::windows_frame::Caption,
    #[cfg(windows)]
    ndof: ndof::Navigation,
    endpoint: String,
    #[cfg(not(target_arch = "wasm32"))]
    native: Option<crate::native::Projects>,
    #[cfg(not(target_arch = "wasm32"))]
    construction: Option<native_building::Inputs>,
    client: (Sender<Event>, Receiver<Event>),
    modeling: api::ModelingApi,
    #[cfg(target_arch = "wasm32")]
    initial_session: Option<api::InitialSession>,
    #[cfg(target_arch = "wasm32")]
    heading_fonts: crate::web_fonts::HeadingFonts,
    #[cfg(target_arch = "wasm32")]
    web_save_point: Option<String>,
    viewport: Viewport,
    transform_preview: Option<crate::viewport::TransformPreview>,
    selected_while_busy: bool,
    view_grid: view_grid::ViewGrid,
    icons: Icons,
    session: Option<String>,
    document_name: String,
    document_path: Option<PathBuf>,
    pending_open_path: Option<PathBuf>,
    #[cfg(target_arch = "wasm32")]
    picked_web_model: Option<api::PickedFile>,
    saving_document: Option<DocumentStamp>,
    document_edits: DocumentEdits,
    after_save: Option<DocumentAction>,
    closing: bool,
    #[cfg(not(target_arch = "wasm32"))]
    projects: projects::Projects,
    #[cfg(not(target_arch = "wasm32"))]
    workspaces: workspaces::Workspaces,
    objects: Vec<Object>,
    outliner_groups: Vec<api::OutlinerGroup>,
    materials: Vec<Material>,
    material_library: materials::Materials,
    selected: Vec<String>,
    hidden_selection: Vec<String>,
    focused_object: Option<String>,
    editable_edges: Vec<String>,
    edit_path: Vec<String>,
    group_click: Option<(String, egui::Pos2, f64)>,
    can_undo: bool,
    can_redo: bool,
    can_group: bool,
    can_paste: bool,
    last_repeatable: Option<Action>,
    pending_repeatable: Option<Action>,
    #[cfg(not(target_arch = "wasm32"))]
    walkthrough: walkthrough::Walkthrough,
    join_segments: join_segments::JoinSegments,
    delivery: Delivery,
    vector_export: Option<vector_export::VectorExport>,
    presentation: presentation::Presentation,
    components: components::Components,
    solid_text: solid_text::SolidText,
    model_info: model_info::ModelInfo,
    #[cfg(not(target_arch = "wasm32"))]
    blender: blender::Blender,
    #[cfg(not(target_arch = "wasm32"))]
    local_mcp: local_mcp::LocalMcp,
    #[cfg(not(target_arch = "wasm32"))]
    python_console: python_console::PythonConsole,
    #[cfg(not(target_arch = "wasm32"))]
    assistant: assistant::Assistant,
    about: about::About,
    annotations: annotations::Annotations,
    north: north::North,
    reference_image: reference_image::ReferenceImage,
    drafting: drafting::Drafting,
    entity_properties: entity_properties::EntityProperties,
    appearance: appearance::Appearance,
    sheets: sheets::Sheets,
    #[cfg(not(target_arch = "wasm32"))]
    bim: bim::Bim,
    #[cfg(not(target_arch = "wasm32"))]
    bim_delivery: bim_delivery::BimDelivery,
    #[cfg(not(target_arch = "wasm32"))]
    terrain: terrain::Terrain,
    #[cfg(not(target_arch = "wasm32"))]
    site: site::Site,
    #[cfg(not(target_arch = "wasm32"))]
    extensions: extensions::Extensions,
    #[cfg(windows)]
    photo_match: photo_match::PhotoWorkspace,
    animation: api::SceneAnimation,
    units: units::State,
    imports: imports::Imports,
    paste_pending: bool,
    dirty: bool,
    busy: bool,
    error: Option<String>,
    chinese: bool,
    inspector_open: Option<bool>,
    other_inspector_open: Option<bool>,
    narrow_layout: bool,
    panel: Panel,
    focus_outliner: bool,
    search: String,
    layer_search: String,
    layer_focus: Option<String>,
    layers: Vec<Layer>,
    active_layer: String,
    views: Vec<SavedView>,
    scene_browser: scene_browser::SceneBrowser,
    tool: Tool,
    gesture: Gesture,
    bevel: bevel::Bevel,
    follow_me: Option<follow_me::FollowMe>,
    precise_scale: Option<precise_scale::PreciseScale>,
    solid_tools: solid_tools::SolidTools,
    #[cfg(not(target_arch = "wasm32"))]
    solid_inspector: solid_inspector::SolidInspector,
    texture_position: texture_position::TexturePosition,
    camera_open: bool,
    shortcuts: shortcuts::Shortcuts,
    pending_gesture: Option<Gesture>,
    tools_open: bool,
    command_search: String,
    focus_commands: bool,
    command_choice: usize,
    command_composing: bool,
    command_return_focus: Option<egui::Id>,
    value_invalid: bool,
    dialog: Option<Dialog>,
    paint_material: Option<String>,
    tape_mode: TapeMode,
    control_tap: tool_cursor::ControlTap,
    alternate_mode: bool,
    plane: modeling_tools::DrawingPlane,
    scale_uniform: bool,
    shift_down: bool,
    circle_sides: usize,
    polygon_sides: usize,
    arc_segments: usize,
    value_text: String,
    value_focus: bool,
    value_point: Option<crate::viewport::PlaneAnchor>,
    value_eye: [f32; 3],
    value_offset: f32,
    value_extrusion: f64,
    current_view: Option<String>,
    confirm: Option<DocumentAction>,
}

impl Workbench {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn standalone(
        cc: &eframe::CreationContext<'_>,
        open: Option<PathBuf>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, "native:".into())?;
        app.native = Some(Default::default());
        if let Some(render) = &cc.wgpu_render_state {
            let info = render.adapter.get_info();
            eprintln!("FORMO standalone · {:?} · {:?} · {}", info.backend, info.device_type, info.name);
        }
        app.switch_language();
        if let Some(path) = open {
            app.begin();
            api::pick_project(path, true, app.client.0.clone(), cc.egui_ctx.clone());
        } else {
            app.connect(&cc.egui_ctx);
        }
        Ok(app)
    }

    fn is_native(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        { false }
        #[cfg(not(target_arch = "wasm32"))]
        { self.native.is_some() }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_snapshot(&mut self, ctx: &Context, job: crate::native::Job, update: Update) {
        self.begin();
        self.modeling.native_snapshot(
            self.native.as_ref().expect("native owner").clone(),
            job, update, self.client.0.clone(), ctx.clone(),
        );
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        endpoint: String,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, endpoint)?;
        app.connect(&cc.egui_ctx);
        app.load_navigation_preferences(&cc.egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        app.load_walkthrough_preferences(&cc.egui_ctx);
        #[cfg(not(target_arch = "wasm32"))]
        app.load_workspaces(&cc.egui_ctx);
        #[cfg(windows)]
        app.load_ndof(&cc.egui_ctx);
        Ok(app)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn new_web(
        cc: &eframe::CreationContext<'_>,
        modeling: api::ModelingApi,
        initial_session: api::InitialSession,
        save_point: Option<String>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, String::new())?;
        app.modeling = modeling;
        app.initial_session = Some(initial_session);
        app.web_save_point = save_point;
        app.begin();
        app.load_navigation_preferences(&cc.egui_ctx);
        Ok(app)
    }

    fn build(
        cc: &eframe::CreationContext<'_>,
        endpoint: String,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let ctx = &cc.egui_ctx;
        chrome::setup(ctx);
        Ok(Self {
            #[cfg(windows)]
            caption: crate::windows_frame::Caption::install(cc)?,
            #[cfg(windows)]
            ndof: ndof::Navigation::new(cc),
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            #[cfg(not(target_arch = "wasm32"))]
            native: None,
            #[cfg(not(target_arch = "wasm32"))]
            construction: None,
            client: mpsc::channel(),
            modeling: Default::default(),
            #[cfg(target_arch = "wasm32")]
            initial_session: None,
            #[cfg(target_arch = "wasm32")]
            heading_fonts: crate::web_fonts::HeadingFonts::new(),
            #[cfg(target_arch = "wasm32")]
            web_save_point: None,
            viewport: Viewport::new(cc),
            transform_preview: None,
            selected_while_busy: false,
            view_grid: view_grid::ViewGrid::default(),
            icons: Icons::new(ctx),
            session: None,
            document_name: String::new(),
            document_path: None,
            pending_open_path: None,
            #[cfg(target_arch = "wasm32")]
            picked_web_model: None,
            saving_document: None,
            document_edits: DocumentEdits::default(),
            after_save: None,
            closing: false,
            #[cfg(not(target_arch = "wasm32"))]
            projects: projects::Projects::default(),
            #[cfg(not(target_arch = "wasm32"))]
            workspaces: workspaces::Workspaces::default(),
            objects: Vec::new(),
            outliner_groups: Vec::new(),
            materials: Vec::new(),
            material_library: materials::Materials::default(),
            selected: Vec::new(),
            hidden_selection: Vec::new(),
            focused_object: None,
            editable_edges: Vec::new(),
            edit_path: Vec::new(),
            group_click: None,
            can_undo: false,
            can_redo: false,
            can_group: true,
            can_paste: false,
            last_repeatable: None,
            pending_repeatable: None,
            #[cfg(not(target_arch = "wasm32"))]
            walkthrough: walkthrough::Walkthrough::default(),
            join_segments: join_segments::JoinSegments::default(),
            delivery: Delivery::default(),
            vector_export: None,
            presentation: presentation::Presentation::default(),
            components: components::Components::default(),
            solid_text: solid_text::SolidText::default(),
            model_info: model_info::ModelInfo::default(),
            #[cfg(not(target_arch = "wasm32"))]
            blender: blender::Blender::default(),
            #[cfg(not(target_arch = "wasm32"))]
            local_mcp: local_mcp::LocalMcp::default(),
            #[cfg(not(target_arch = "wasm32"))]
            python_console: python_console::PythonConsole::default(),
            #[cfg(not(target_arch = "wasm32"))]
            assistant: assistant::Assistant::default(),
            about: about::About::new(cc.wgpu_render_state.as_ref()),
            annotations: annotations::Annotations::default(),
            north: north::North::default(),
            reference_image: reference_image::ReferenceImage::default(),
            drafting: drafting::Drafting::default(),
            entity_properties: entity_properties::EntityProperties::default(),
            appearance: appearance::Appearance::default(),
            sheets: sheets::Sheets::default(),
            #[cfg(not(target_arch = "wasm32"))]
            bim: bim::Bim::default(),
            #[cfg(not(target_arch = "wasm32"))]
            bim_delivery: bim_delivery::BimDelivery::default(),
            #[cfg(not(target_arch = "wasm32"))]
            terrain: terrain::Terrain::default(),
            #[cfg(not(target_arch = "wasm32"))]
            site: site::Site::default(),
            #[cfg(not(target_arch = "wasm32"))]
            extensions: extensions::Extensions::default(),
            #[cfg(windows)]
            photo_match: photo_match::PhotoWorkspace::default(),
            animation: api::SceneAnimation::default(),
            units: units::State::default(),
            imports: imports::Imports::default(),
            paste_pending: false,
            dirty: false,
            busy: false,
            error: None,
            chinese: false,
            inspector_open: None,
            other_inspector_open: None,
            narrow_layout: false,
            panel: Panel::Structure,
            focus_outliner: false,
            search: String::new(),
            layer_search: String::new(),
            layer_focus: None,
            layers: Vec::new(),
            active_layer: String::new(),
            views: Vec::new(),
            scene_browser: scene_browser::SceneBrowser::default(),
            tool: Tool::Select,
            gesture: Gesture::default(),
            bevel: bevel::Bevel::default(),
            follow_me: None,
            precise_scale: None,
            solid_tools: solid_tools::SolidTools::default(),
            #[cfg(not(target_arch = "wasm32"))]
            solid_inspector: solid_inspector::SolidInspector::default(),
            texture_position: texture_position::TexturePosition::default(),
            camera_open: false,
            shortcuts: shortcuts::Shortcuts::load(ctx.os()),
            pending_gesture: None,
            tools_open: false,
            command_search: String::new(),
            focus_commands: false,
            command_choice: 0,
            command_composing: false,
            command_return_focus: None,
            value_invalid: false,
            dialog: None,
            paint_material: None,
            tape_mode: TapeMode::default(),
            control_tap: Default::default(),
            alternate_mode: false,
            plane: Default::default(),
            scale_uniform: false,
            shift_down: false,
            circle_sides: 24,
            polygon_sides: 6,
            arc_segments: 16,
            value_text: String::new(),
            value_focus: false,
            value_point: None,
            value_eye: [0.0; 3],
            value_offset: 0.0,
            value_extrusion: 0.0,
            current_view: None,
            confirm: None,
        })
    }

    fn t<'a>(&self, english: &'a str, chinese: &'a str) -> &'a str {
        if self.chinese { chinese } else { english }
    }

    fn begin(&mut self) {
        // A newer operation owns the busy state and any follow-up action.
        if self.saving_document.take().is_some() {
            self.after_save = None;
        }
        self.selected_while_busy = false;
        self.busy = true;
        self.error = None;
        self.delivery.notice = None;
        self.imports.clear_notice();
    }

    fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
        #[cfg(not(target_arch = "wasm32"))]
        if dirty {
            self.projects.schedule_backup(self.imports.save);
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("formo"))
        {
            let _ = canvas.set_attribute("data-dirty", if dirty { "true" } else { "false" });
            let state = self.document_edits;
            let _ = canvas.set_attribute("data-save-point", &format!("{}:{}:{}",
                state.saved.history, state.saved.local, state.current.local));
        }
    }

    fn mark_document_changed(&mut self) {
        self.document_edits.current.local += 1;
        self.set_dirty(true);
    }

    fn apply_history_state(&mut self, state: u64, replaced: bool) {
        if replaced {
            self.document_edits = DocumentEdits::loaded(state);
            #[cfg(target_arch = "wasm32")]
            if let Some(point) = self.web_save_point.take() {
                let mut fields = point.split(':').filter_map(|field| field.parse::<u64>().ok());
                if let (Some(history), Some(saved_local), Some(current_local)) = (fields.next(), fields.next(), fields.next()) {
                    self.document_edits.saved = DocumentStamp { history, local: saved_local };
                    self.document_edits.current.local = current_local;
                }
            }
            self.set_dirty(self.document_edits.dirty());
        } else if self.document_edits.current.history != state {
            self.document_edits.current.history = state;
            #[cfg(not(target_arch = "wasm32"))]
            if self.dirty && !self.document_edits.dirty() {
                self.retire_recovery();
            }
            self.set_dirty(self.document_edits.dirty());
        }
    }

    fn connect(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.native_snapshot(ctx, crate::native::Job::New, Update::Replaced);
            return;
        }
        self.begin();
        self.modeling.snapshot(
            api::initial_session_request(&self.endpoint),
            Update::Demo,
            self.client.0.clone(),
            ctx.clone(),
        );
    }

    fn session_url(&self, operation: &str) -> Option<String> {
        if self.is_native() {
            return None;
        }
        self.session
            .as_ref()
            .map(|id| format!("{}/api/session/{id}/{operation}", self.endpoint))
    }

    fn command(&mut self, ctx: &Context, mut command: Value, update: Update) {
        if let Some(session) = self.session.as_ref().filter(|_| !self.busy) {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                match crate::native::command(&command, &self.objects) {
                    Ok(request) => self.submit_native(ctx, request, update),
                    Err(error) => {
                        self.error = Some(error);
                        self.pending_repeatable = None;
                        self.pending_gesture = None;
                        self.cancel_transform();
                    }
                }
                return;
            }
            let url = format!("{}/api/session/{session}", self.endpoint);
            if let Some(slot) = self.extra_pane() {
                command["pane"] = json!(slot);
            }
            self.begin();
            self.modeling
                .command(url, command, update, self.client.0.clone(), ctx.clone());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn submit_native(&mut self, ctx: &Context, mut request: formo_api::Request, update: Update) {
        if self.busy || !self.is_native() {
            return;
        }
        if let (Some(session), Some(revision)) = (self.session.clone(), self.modeling.revision()) {
            if request.base.is_none() {
                request.base = Some(revision.to_owned());
            }
            self.native_snapshot(ctx, crate::native::Job::Command { session, request }, update);
        }
    }

    fn edit(&mut self, ctx: &Context, command: Value) {
        let op = command["op"].as_str();
        if matches!(op, Some("group_reparent" | "undo" | "redo")) {
            self.command(ctx, command, Update::OutlinerHistory);
            return;
        }
        let select_result = matches!(
            op,
            Some(
                "line"
                    | "rectangle"
                    | "inset_rectangle"
                    | "inset_loop"
                    | "move_opening_edge"
                    | "move_partition_edge"
                    | "move_element"
                    | "circle"
                    | "polygon"
                    | "extrude"
                    | "push_pull"
                    | "offset"
                    | "follow_me"
                    | "make_group"
                    | "component_make"
                    | "paste"
                    | "paste_in_place"
                    | "join_segments"
                    | "component_place"
                    | "curve_segments"
                    | "solid_operation"
                    | "texture_position"
            )
        ) || (self.is_native() && op == Some("explode"))
            || (op == Some("move") || self.is_native() && op == Some("rotate"))
            && command["copy"] == true;
        let line = op == Some("line");
        self.command(
            ctx,
            command,
            Update::Edited {
                select_result,
                line,
            },
        );
    }

    fn apply_document_action(&mut self, ctx: &Context, action: DocumentAction) {
        match action {
            #[cfg(not(target_arch = "wasm32"))]
            DocumentAction::New | DocumentAction::Demo => self.create_project(ctx, action),
            #[cfg(target_arch = "wasm32")]
            DocumentAction::New => self.command(ctx, json!({"op": "new"}), Update::Replaced),
            #[cfg(target_arch = "wasm32")]
            DocumentAction::Demo => self.command(ctx, json!({"op": "demo"}), Update::Demo),
            DocumentAction::Open => {
                #[cfg(not(target_arch = "wasm32"))]
                api::use_document_directory(self.document_path.as_deref());
                #[cfg(target_arch = "wasm32")]
                if let Some(file) = self.picked_web_model.take() {
                    self.begin();
                    self.open_web_model(ctx, file);
                    return;
                }
                self.begin();
                api::pick_file(self.is_native(), self.client.0.clone(), ctx.clone());
            }
            DocumentAction::Close => {
                #[cfg(not(target_arch = "wasm32"))]
                self.close_window(ctx);
                #[cfg(target_arch = "wasm32")]
                self.finish_close(ctx);
            }
            #[cfg(not(target_arch = "wasm32"))]
            DocumentAction::CloseProject => self.close_project(ctx),
        }
    }

    fn finish_close(&mut self, ctx: &Context) {
        self.closing = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn request_document_action(&mut self, ctx: &Context, action: DocumentAction) {
        if self.busy {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(action, DocumentAction::Open) {
            self.picked_web_model = None;
            self.apply_document_action(ctx, action);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            action,
            DocumentAction::New | DocumentAction::Demo | DocumentAction::Open
        ) {
            self.apply_document_action(ctx, action);
            return;
        }
        if self.dirty {
            self.confirm = Some(action);
        } else {
            self.apply_document_action(ctx, action);
        }
    }

    fn begin_save(&mut self, ctx: &Context) -> api::SaveReply {
        self.begin();
        self.saving_document = Some(self.document_edits.current);
        api::SaveReply {
            sequence: self.modeling.next_request(),
            tx: self.client.0.clone(),
            ctx: ctx.clone(),
        }
    }

    fn save(&mut self, ctx: &Context, mode: api::SaveMode) {
        #[cfg(not(target_arch = "wasm32"))]
        api::use_document_directory(self.document_path.as_deref());
        if !self.edit_path.is_empty() {
            self.command(
                ctx,
                json!({"op":"leave_all_groups"}),
                Update::Context { save: Some(mode) },
            );
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(host) = self.native.clone() {
            if !self.busy && let (Some(session), Some(revision)) =
                (self.session.clone(), self.modeling.revision().map(String::from))
            {
                let reply = self.begin_save(ctx);
                api::native_download(host, session, revision, self.capture_native_view(), mode.destination(&self.document_path),
                    reply);
            }
            return;
        }
        let mut parameters = self.view_save_parameters();
        if let Some(revision) = self.modeling.revision() {
            parameters.push_str("&base=");
            parameters.push_str(&urlencoding::encode(revision));
        }
        if let Some(url) = self
            .session_url(&format!("download?{parameters}"))
            .filter(|_| !self.busy)
        {
            let path = mode.destination(&self.document_path);
            api::download(url, path, self.begin_save(ctx));
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn open_web_model(&mut self, ctx: &Context, file: api::PickedFile) {
        if let Some(url) =
            self.session_url(&format!("open?name={}", urlencoding::encode(&file.name)))
        {
            self.pending_open_path = file.path;
            self.modeling.snapshot(
                api::Request::upload(url, file.bytes),
                Update::Opened,
                self.client.0.clone(),
                ctx.clone(),
            );
        } else {
            self.busy = false;
        }
    }

    fn complete_model_patch(&self, snapshot: &mut Snapshot) -> Result<(), String> {
        if snapshot.placement_only {
            if snapshot.group_splices.is_some()
                || self.session.as_ref() != Some(&snapshot.session)
                || !self.modeling.same_document(&snapshot.document_id)
            {
                return Err("Instance placement belongs to another document or update.".into());
            }
            let mesh = snapshot
                .mesh
                .as_mut()
                .ok_or("Missing instance placement data.")?;
            let objects = snapshot
                .objects
                .as_deref()
                .ok_or("Missing instance placement targets.")?;
            self.viewport.complete_placement_patch(mesh, objects)?;
        } else if let (Some(mesh), Some(spans)) = (&mut snapshot.mesh, &snapshot.group_splices) {
            self.viewport.complete_group_patch(mesh, spans)?;
        }
        Ok(())
    }

    fn recover_model_patch(&mut self, ctx: &Context, error: String) {
        self.cancel_native_line();
        self.cancel_transform();
        self.pending_gesture = None;
        self.error = Some(error);
        self.resync_model(ctx);
    }

    fn resync_model(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && let Some(session) = self.session.clone() {
            self.native_snapshot(ctx, crate::native::Job::Refresh(session), Update::Resynced);
            return;
        }
        if let Some(session) = &self.session {
            self.busy = true;
            self.modeling.snapshot(
                api::Request::get(format!("{}/api/session/{session}", self.endpoint)),
                Update::Resynced,
                self.client.0.clone(),
                ctx.clone(),
            );
        }
    }

    fn apply_translation(
        &mut self,
        ack: api::GroupTranslationAck,
        update: Update,
    ) -> Result<(), String> {
        if !matches!(
            update,
            Update::Edited {
                select_result: false,
                line: false
            }
        ) || self.session.as_deref() != Some(&ack.session)
            || !self.modeling.accepts_translation(&ack)
        {
            return Err("Group translation does not match the pending edit.".into());
        }
        self.viewport
            .apply_group_translation(&ack.translation, &mut self.objects)?;
        self.sync_view_geometry();
        self.modeling
            .applied(Some(ack.revision), Some(ack.document_id));
        self.can_undo = ack.can_undo;
        self.can_redo = ack.can_redo;
        self.transform_preview = None;
        self.invalidate_components(false);
        self.sheets.invalidate_preview();
        self.reset_animation_media();
        self.bevel.invalidate(|_| true); // Membership is unchanged.
        #[cfg(not(target_arch = "wasm32"))]
        self.invalidate_bim();
        self.finish_gesture(false);
        self.apply_history_state(ack.history_state, false);
        Ok(())
    }

    fn received(&mut self, ctx: &Context, render: Option<&RenderState>) {
        while let Ok(event) = self.client.1.try_recv() {
            match event {
                Event::Snapshot(sequence, result, update) => {
                    if !self.modeling.accepts(sequence) {
                        continue;
                    }
                    self.busy = false;
                    let repeat = self.pending_repeatable.take();
                    let history = self.document_edits.current.history;
                    if result.is_err() {
                        self.cancel_transform();
                    }
                    match result {
                        Ok(api::ModelReply::Translation(ack)) => {
                            if let Err(error) = self.apply_translation(ack, update) {
                                self.recover_model_patch(ctx, error);
                            }
                        }
                        Ok(api::ModelReply::Full(mut snapshot)) => {
                            if let Err(error) = self.complete_model_patch(&mut snapshot) {
                                self.recover_model_patch(ctx, error);
                                continue;
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            self.before_project_snapshot(&snapshot, &update);
                            #[cfg(target_arch = "wasm32")]
                            self.heading_fonts.request(ctx, &snapshot);
                            self.apply_snapshot(snapshot, update, render);
                            if matches!(update, Update::Edited { .. })
                                && history != self.document_edits.current.history
                                && repeat.is_some()
                            {
                                self.last_repeatable = repeat;
                            }
                            self.solid_operation_finished(true);
                            #[cfg(not(target_arch = "wasm32"))]
                            self.after_project_snapshot(ctx);
                            if !self.is_native() && matches!(update, Update::Demo | Update::Replaced | Update::Opened) {
                                self.check_video(ctx);
                            }
                            if let Update::Context { save: Some(mode) } = update {
                                self.save(ctx, mode);
                            }
                        }
                        Err(error) => {
                            self.pending_gesture = None;
                            self.pending_open_path = None;
                            self.after_save = None;
                            #[cfg(not(target_arch = "wasm32"))]
                            self.projects.failed();
                            self.error = Some(error);
                            self.solid_operation_finished(false);
                        }
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                Event::Picked(Ok(Some(file))) => self.open_picked_project(ctx, file),
                #[cfg(target_arch = "wasm32")]
                Event::Picked(Ok(Some(file))) => {
                    if self.dirty {
                        self.picked_web_model = Some(file);
                        self.confirm = Some(DocumentAction::Open);
                        self.busy = false;
                    } else {
                        self.open_web_model(ctx, file);
                    }
                }
                Event::Picked(Ok(None)) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    self.projects.failed();
                }
                Event::Picked(Err(error)) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    self.projects.failed();
                    self.error = Some(error);
                }
                // A download, file picker or disk write may finish after a
                // different snapshot has replaced the original document.
                Event::Downloaded(sequence, ..) | Event::Saved(sequence, ..)
                    if self.saving_document.is_none() || !self.modeling.accepts(sequence) => continue,
                Event::Downloaded(sequence, result, path) => match result {
                    Ok(bytes) => {
                        #[cfg(not(target_arch = "wasm32"))]
                        let saved_url = self.session_url("saved-name").filter(|_| path.is_none());
                        let name = if self.document_path.is_none()
                            && self.document_name == "Courtyard Pavilion.igz"
                        {
                            format!("Courtyard Pavilion - edited.{}", api::DOCUMENT_EXTENSION)
                        } else {
                            format!(
                                "{}.{}",
                                api::document_stem(&self.document_name),
                                api::DOCUMENT_EXTENSION
                            )
                        };
                        api::save_file(
                            name,
                            path,
                            bytes,
                            #[cfg(not(target_arch = "wasm32"))]
                            self.projects.inactive_paths(),
                            #[cfg(not(target_arch = "wasm32"))]
                            self.imports.save.backup_previous,
                            #[cfg(not(target_arch = "wasm32"))]
                            saved_url,
                            #[cfg(not(target_arch = "wasm32"))]
                            self.native.as_ref().and_then(|host| {
                                self.document_path.clone().map(|path| api::SourceFile {
                                    path,
                                    stamp: self.session.as_deref().and_then(|id| host.source(id)),
                                })
                            }),
                            api::SaveReply { sequence, tx: self.client.0.clone(), ctx: ctx.clone() },
                        );
                    }
                    Err(error) => {
                        self.busy = false;
                        self.saving_document = None;
                        self.after_save = None;
                        self.error = Some(error);
                        #[cfg(not(target_arch = "wasm32"))]
                        self.local_mcp_saved(ctx, false);
                    }
                },
                Event::Saved(_, result, _stamp) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    let wrote_file = result.as_ref().is_ok_and(|path| path.is_some());
                    let action = self.after_save.take();
                    let saved_stamp = self.saving_document.take();
                    match result {
                        Ok(Some(path)) => {
                            if !cfg!(target_arch = "wasm32") {
                                if let Some(name) = path.file_name() {
                                    let name = name.to_string_lossy();
                                    self.sheets.document_saved(&self.document_name, &name);
                                    self.document_name = name.into_owned();
                                }
                                self.document_path = Some(path);
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            if let (Some(host), Some(id)) = (&self.native, self.session.as_deref()) {
                                host.saved(id, _stamp);
                            }
                            if let Some(saved) = saved_stamp {
                                self.document_edits.saved = saved;
                                self.set_dirty(self.document_edits.dirty());
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            self.project_saved();
                            if let Some(action) = action {
                                if self.dirty {
                                    self.confirm = Some(action);
                                } else {
                                    self.apply_document_action(ctx, action);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    self.local_mcp_saved(ctx, wrote_file);
                }
                #[cfg(not(target_arch = "wasm32"))]
                Event::SaveBackupWarning(seq, _) | Event::SaveNameWarning(seq, _)
                    if !self.modeling.accepts(seq) => continue,
                #[cfg(not(target_arch = "wasm32"))]
                Event::SaveBackupWarning(_, error) => self.error = Some(format!("{} {error}",
                    self.t("The model was saved, but its previous-version backup could not be written.", "模型已保存，但未能写入上一版备份。"))),
                #[cfg(not(target_arch = "wasm32"))]
                Event::SaveNameWarning(_, error) => self.error = Some(format!("{} {error}",
                    self.t("The model was saved, but its name could not be updated in the session.", "模型已保存，但未能同步会话中的文件名。"))),
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, update: Update, render: Option<&RenderState>) {
        let accept_selection = !self.selected_while_busy;
        self.transform_preview = None;
        let native_edit = self.is_native() && self.modeling.revision() != snapshot.revision.as_deref();
        let new_document = self
            .modeling
            .applied(snapshot.revision, snapshot.document_id);
        self.animation = snapshot.animation;
        #[cfg(target_arch = "wasm32")]
        if self.session.as_ref() != Some(&snapshot.session)
            && let Some(canvas) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id("formo"))
        {
            let _ = canvas.set_attribute("data-session", &snapshot.session);
        }
        let replaced = matches!(update, Update::Demo | Update::Replaced | Update::Opened)
            || (new_document && matches!(update, Update::Resynced));
        if replaced {
            // Keep the prewarmed renderer when the first document arrives.
            if self.saving_document.take().is_some() {
                self.after_save = None;
            }
            self.reference_image = Default::default();
            self.solid_text.close();
            self.reset_view_grid(render.filter(|_| self.session.is_some()));
            #[cfg(not(target_arch = "wasm32"))]
            { self.construction = None; }
            self.document_name = snapshot.name;
            self.document_path = self.pending_open_path.take();
        }
        self.session = Some(snapshot.session);
        self.can_undo = snapshot.can_undo;
        self.can_redo = snapshot.can_redo;
        self.can_group = snapshot.can_group;
        self.solid_tools.available = snapshot.solid_tools_available;
        self.can_paste = snapshot.can_paste;
        self.north.degrees = snapshot.north_deg;
        self.apply_history_state(snapshot.history_state, replaced);
        if matches!(update, Update::Clipboard) {
            return;
        }
        self.load_units(snapshot.units);
        if snapshot.mesh.is_some() {
            self.invalidate_components(replaced);
        }
        let cuts_changed = self.annotations.apply(snapshot.annotations);
        self.load_sheets(snapshot.sheets, replaced);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.terrain.apply(snapshot.terrain, replaced);
            self.site.apply(snapshot.site, replaced);
            self.invalidate_bim();
            self.blender.refresh_lights(replaced);
        }
        if replaced {
            self.reset_materials();
        }
        self.reset_animation_media();
        let visibility_changed = snapshot.layers.iter().any(|layer| {
            self.layers
                .iter()
                .any(|old| old.name == layer.name && old.visible != layer.visible)
        });
        self.layers = snapshot.layers;
        self.drafting.apply(snapshot.drafting, snapshot.drafting_import, replaced);
        self.layer_focus = self
            .layer_focus
            .take()
            .filter(|name| self.layers.iter().any(|layer| layer.name == *name));
        self.active_layer = snapshot.active_layer;
        self.views = snapshot.views;
        self.scene_browser.update(snapshot.scene_folders, replaced);
        self.load_view_scenes(snapshot.current_view, snapshot.pane_views);
        if let Some(groups) = snapshot.outliner_groups {
            self.outliner_groups = groups;
        } else if replaced {
            self.outliner_groups.clear();
        }
        if let Some(objects) = snapshot.objects {
            if snapshot.group_splices.is_some() || snapshot.placement_only {
                let mut updates: std::collections::HashMap<_, _> = objects
                    .into_iter()
                    .map(|obj| (obj.id.clone(), obj))
                    .collect();
                for obj in &mut self.objects {
                    if let Some(updated) = updates.remove(&obj.id) {
                        *obj = updated;
                    }
                }
            } else {
                self.objects = objects;
            }
        }
        if let Some(edges) = snapshot.editable_edges {
            self.editable_edges = edges;
        }
        if snapshot.mesh.is_some() {
            self.follow_me = None;
        }
        self.bevel.invalidate(|id| {
            self.editable_edges.iter().any(|edge| edge == id)
                || self
                    .objects
                    .iter()
                    .any(|object| object.id == id && object.editable && !object.hidden)
        });
        self.materials = snapshot.materials;
        if native_edit && self.paint_material.as_ref().is_some_and(|brush| {
            !self.materials.iter().any(|m| m.name == *brush)
        }) {
            self.paint_material = None;
        }
        let previous_display = self.viewport.display;
        let line = matches!(update, Update::Edited { line: true, .. });
        let refresh_appearance =
            snapshot.mesh.is_some() && snapshot.group_splices.is_none() && !snapshot.placement_only;
        if let Some(mesh) = snapshot.mesh {
            // The first segment, continuation, closure and in-chain undo all
            // use the same canvas. Do not refit it under the next pointer.
            let drawing = native_edit && !replaced
                && (line || matches!(self.pending_gesture, Some(Gesture::Line { .. })));
            self.viewport.set_scene_update(mesh, snapshot.group_splices.as_deref(), drawing);
            self.sync_view_geometry();
        }
        if refresh_appearance {
            self.load_view_appearance(snapshot.appearance, snapshot.pane_appearance, replaced);
        }
        let appearance_changed = previous_display != self.viewport.display;
        let line_closed = !self.is_native() && line && snapshot.selected.is_some();
        if self.is_native()
            && let Some(Gesture::Line { points, owner }) = &mut self.pending_gesture
        {
            // An undo can shorten the chain, but it cannot assign a new owner.
            // Never infer identity from whatever happened to be selected before.
            if !accept_selection {
                self.pending_gesture = Some(Gesture::Idle);
            } else if line {
                match snapshot.selection.as_slice() {
                    [id] if owner.as_ref().is_none_or(|bound| bound == id) => {
                        *owner = Some(id.clone());
                    }
                    _ => self.pending_gesture = Some(Gesture::Idle),
                }
            } else if points.len() > 1 && owner.is_none() {
                self.pending_gesture = Some(Gesture::Idle);
            }
        }
        let changed_context = self.edit_path != snapshot.edit_path
            || matches!(update, Update::Context { .. } | Update::OutlinerPicked);
        #[cfg(not(target_arch = "wasm32"))]
        self.plugin_snapshot(snapshot.edit_ids, replaced);
        self.edit_path = snapshot.edit_path;
        if changed_context {
            self.selected.clear();
            self.hidden_selection.clear();
            self.focused_object = None;
            self.set_tool(Tool::Select);
        } else {
            let select_result = accept_selection
                && matches!(update, Update::Edited { select_result: true, .. });
            let retained = self.selected.len() + self.hidden_selection.len();
            let checks = retained + if select_result { snapshot.selection.len() } else { 0 };
            let exists = id_membership(
                self.objects.iter().filter(|obj| obj.editable).map(|obj| &obj.id)
                    .chain(&self.editable_edges),
                checks,
            );
            let hidden = id_membership(
                self.objects.iter().filter(|obj| obj.hidden).map(|obj| &obj.id),
                retained,
            );
            for list in [
                std::mem::take(&mut self.selected),
                std::mem::take(&mut self.hidden_selection),
            ] {
                for id in list {
                    if exists(&id) {
                        self.selected.push(id);
                    } else if hidden(&id) {
                        self.hidden_selection.push(id);
                    }
                }
            }
            self.focused_object = self
                .focused_object
                .take()
                .filter(|id| self.objects.iter().any(|object| object.id == *id));
            if select_result {
                let selection: Vec<_> = snapshot
                    .selection
                    .iter()
                    .filter(|id| exists(id))
                    .cloned()
                    .collect();
                if !selection.is_empty() {
                    self.selected = selection;
                    self.hidden_selection.clear();
                    self.focused_object = None;
                }
            }
        }
        match update {
            Update::SceneShown => {
                if !self.viewport.locked
                    && let Some(pose) = self
                        .views
                        .iter()
                        .find(|view| Some(&view.id) == self.current_view.as_ref())
                        .and_then(|view| view.camera)
                {
                    self.viewport.apply_pose(&pose);
                }
                if visibility_changed
                    || cuts_changed
                    || appearance_changed
                    || snapshot.hidden_objects_changed
                {
                    self.mark_document_changed();
                }
            }
            Update::Resynced => {
                self.pending_gesture = None;
                self.set_tool(Tool::Select);
                if accept_selection && let Some(ids) = snapshot.outliner_selection {
                    self.apply_outliner_selection(ids);
                }
            }
            Update::Selection => {
                self.set_tool(Tool::Select);
                if accept_selection {
                    self.selected = snapshot.selection;
                    self.hidden_selection.clear();
                    self.focused_object = None;
                }
            }
            Update::OutlinerPicked => {
                if accept_selection {
                    self.selected = snapshot.selection;
                }
            }
            Update::OutlinerHistory => {
                if accept_selection {
                    if snapshot.curve_history {
                        self.selected = snapshot.selection;
                        self.hidden_selection.clear();
                        self.focused_object = None;
                    } else if let Some(ids) = snapshot.outliner_selection {
                        self.apply_outliner_selection(ids);
                    }
                }
            }
            Update::Demo
            | Update::Replaced
            | Update::Opened
            | Update::Edited { .. }
            | Update::Context { .. }
            | Update::Clipboard => {}
        }
        // Only an edit submitted by the gesture can advance its anchors.
        // Undoing an intervening material edit must not pop a line segment.
        if native_edit && !replaced && self.pending_gesture.is_none()
            && !matches!(self.gesture, Gesture::Idle)
        {
            self.set_tool(if self.gesture.linked() { Tool::Select } else { self.tool });
        }
        self.finish_gesture(line_closed);
        self.invalidate_solid_pick();
        if replaced {
            self.selected.clear();
            self.hidden_selection.clear();
            self.focused_object = None;
            self.search.clear();
            self.layer_search.clear();
            self.layer_focus = None;
            self.paint_material = None;
            self.camera_open = false;
            self.set_tool(Tool::Select);
            self.viewport.set_view(View::Perspective);
            if matches!(update, Update::Demo) && snapshot.views_home.is_null() {
                self.viewport.fit_opening_view();
            }
            self.read_view_home(snapshot.views_home);
        }
        if matches!(update, Update::Resynced) {
            self.error = Some(
                self.t(
                    "The document has been refreshed. Check the edit before trying again.",
                    "已同步当前文档，请核对编辑结果后再试。",
                )
                .to_owned(),
            );
        }
        #[cfg(windows)]
        self.refresh_photo_match(replaced);
    }

    fn apply_outliner_selection(&mut self, ids: Vec<String>) {
        self.set_tool(Tool::Select);
        self.selected.clear();
        self.hidden_selection.clear();
        self.focused_object = None;
        for id in ids {
            if let Some(object) = self.objects.iter().find(|object| object.id == id) {
                if object.editable {
                    self.selected.push(id);
                } else if object.hidden {
                    self.hidden_selection.push(id);
                }
            }
        }
    }

    fn clear_single_use_mode(&mut self) {
        if matches!(self.tool, Tool::Move | Tool::Rotate | Tool::Extrude | Tool::Line) {
            self.alternate_mode = false;
        }
    }

    fn finish_gesture(&mut self, line_closed: bool) {
        if let Some(gesture) = self.pending_gesture.take() {
            self.clear_single_use_mode();
            self.plane = Default::default();
            self.viewport.axis_lock = None;
            self.value_point = None;
            // A revision change invalidates the local grip. Never silently
            // turn the next vertex or edge click into a placement drag.
            self.gesture = if self.gesture.linked() && matches!(gesture, Gesture::Idle) {
                Gesture::PickLinked
            } else if line_closed { Gesture::Idle } else { gesture };
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        #[cfg(not(target_arch = "wasm32"))]
        self.end_plugin_tool();
        #[cfg(not(target_arch = "wasm32"))]
        self.stop_tracing();
        self.north.cancel();
        self.reference_image = Default::default();
        self.follow_me = None;
        #[cfg(not(target_arch = "wasm32"))]
        self.walkthrough.close();
        self.join_segments.close();
        self.precise_scale = None;
        self.solid_tools.close();
        self.texture_position.close();
        self.transform_preview = None;
        self.viewport.cancel_navigation();
        self.viewport.axis_lock = None;
        self.cancel_component_placement();
        self.cancel_solid_text_placement();
        self.cancel_annotation();
        #[cfg(not(target_arch = "wasm32"))]
        self.cancel_terrain_placement();
        self.tool = tool;
        self.plane = Default::default();
        self.bevel.reset_targets();
        if tool == Tool::Bevel {
            self.camera_open = false;
            self.start_bevel();
        }
        self.delivery.notice = None;
        self.group_click = None;
        self.gesture = Gesture::default();
        self.error = None;
        self.control_tap = Default::default();
        self.alternate_mode = false;
        self.scale_uniform = false;
        self.shift_down = false;
        self.value_text.clear();
        self.value_invalid = false;
        self.value_focus = false;
        self.value_point = None;
        self.paste_pending = false;
        if tool == Tool::Tape {
            self.tape_mode = TapeMode::default();
        }
        if tool == Tool::Paint {
            self.inspector_open = Some(true);
            self.panel = Panel::Structure;
        }
    }

    fn edit_group(&mut self, ctx: &Context, entering: Option<String>) {
        let command = if let Some(id) = entering {
            json!({"op":"enter_group", "id":id})
        } else {
            json!({"op":"leave_group"})
        };
        self.command(ctx, command, Update::Context { save: None });
    }

    fn double_click_group(&mut self, ctx: &Context, id: Option<&str>) -> bool {
        if self.is_native() {
            return false;
        }
        let previous = self.group_click.take();
        let Some(id) = id.filter(|id| {
            self.objects
                .iter()
                .any(|obj| obj.id == *id && obj.kind == "group" && obj.editable)
        }) else {
            return false;
        };
        let (Some(point), time) = ctx.input(|input| (input.pointer.interact_pos(), input.time))
        else {
            return false;
        };
        let (delay, distance) = ctx.options(|options| {
            (
                options.input_options.max_double_click_delay,
                options.input_options.max_click_dist,
            )
        });
        if previous.is_some_and(|(last, at, when)| {
            last == id && time - when <= delay && at.distance(point) <= distance
        }) {
            self.edit_group(ctx, Some(id.to_owned()));
            true
        } else {
            self.group_click = Some((id.to_owned(), point, time));
            false
        }
    }

    fn begin_selection_change(&mut self) {
        self.cancel_native_line();
        if self.busy {
            self.selected_while_busy = true;
        } else {
            self.cancel_transform();
        }
        self.focused_object = None;
    }

    fn select(&mut self, ids: impl IntoIterator<Item = String>, modifiers: egui::Modifiers) {
        self.begin_selection_change();
        if !modifiers.shift && !modifiers.ctrl {
            self.selected.clear();
            self.hidden_selection.clear();
        }
        for id in ids {
            if let Some(index) = self.selected.iter().position(|current| *current == id) {
                if modifiers.shift {
                    self.selected.remove(index);
                }
            } else if !modifiers.shift || !modifiers.ctrl {
                self.selected.push(id);
            }
        }
    }

    fn header(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("caption")
            .exact_height(chrome::CAPTION_HEIGHT)
            .frame(chrome::strip().inner_margin(egui::Margin::symmetric(12, 0)))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let width = ctx.content_rect().width();
                let narrow = chrome::narrow_workspace(width);
                let compact = width < chrome::COMPACT_WIDTH;
                let overflow = compact;
                let trailing_edge = bar.right() - chrome::WINDOW_CONTROLS_SPACE;
                let right = Rect::from_min_max(
                    egui::pos2(
                        trailing_edge
                            - if overflow {
                                126.0
                            } else {
                                370.0
                            },
                        bar.top(),
                    ),
                    egui::pos2(trailing_edge, bar.bottom()),
                );
                let left = Rect::from_min_max(bar.min, egui::pos2(right.left(), bar.bottom()));
                let row = Layout::left_to_right(Align::Center);
                let mut leading = ui.new_child(
                    UiBuilder::new()
                        .id_salt("project")
                        .max_rect(left)
                        .layout(row),
                );
                leading.set_clip_rect(left);
                leading.spacing_mut().item_spacing.x = if narrow { 9.0 } else { 6.0 };
                if !narrow {
                    leading.add_space(if compact { 4.0 } else { 12.0 });
                }
                let menu_label = self.t("Main Menu", "主菜单");
                let brand_menu = if narrow {
                    let button = self.icons.image("foldline", 32.0).map_or_else(
                        || egui::Button::new("☰"),
                        egui::Button::image,
                    );
                    let response = leading.add_sized([38.0, 36.0], button.frame_when_inactive(false));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, menu_label)
                    });
                    response.on_hover_text(menu_label)
                } else {
                    if let Some(icon) = self.icons.image("foldline", if compact { 32.0 } else { 38.0 }) {
                        leading.add(icon);
                    }
                    leading.label(RichText::new("FORMO · 方墨").font(FontId::new(
                        if compact { 23.0 } else { 30.0 },
                        chrome::brand_family(),
                    )));
                    self.icon_button(&mut leading, "chevron_down", menu_label, true)
                };
                #[cfg(windows)]
                let brand_right = brand_menu.rect.left();
                chrome::menu(&brand_menu)
                    .anchor(Rect::from_min_max(
                        brand_menu.rect.min,
                        egui::pos2(brand_menu.rect.right(), bar.bottom()),
                    ))
                    .show(|ui| self.main_menu(ui));
                leading.add_space(0.0);
                vertical_rule(&mut leading, 34.0);
                leading.add_space(3.0);
                let status_font = FontId::proportional(if compact { 16.0 } else { 18.0 });
                let saved = self.t("✓ Saved", "✓ 已保存");
                let unsaved = self.t("Unsaved", "未保存");
                let status_width = if compact && self.session.is_some() {
                    24.0
                } else if self.session.is_some() {
                    let text_width = [saved, unsaved]
                        .into_iter()
                        .map(|status| {
                            leading.painter()
                                .layout_no_wrap(status.to_owned(), status_font.clone(), INK)
                                .size().x
                        })
                        .fold(0.0, f32::max);
                    text_width + leading.spacing().item_spacing.x + 4.0
                } else {
                    0.0
                };
                let sheets = self.sheets_active();
                let modes = [
                    ("model", self.t("Model", "模型"), None, !sheets),
                    (
                        "present",
                        self.t("Present", "演示"),
                        Some(Action::Present),
                        false,
                    ),
                    (
                        "sheet_pages",
                        Action::SheetComposer.label(self),
                        Some(Action::SheetComposer),
                        sheets,
                    ),
                ];
                let gap = leading.spacing().item_spacing.x;
                let mode_font = if compact { 16.0 } else { 17.0 };
                let text_mode_width = modes
                    .iter()
                    .map(|(_, label, _, _)| {
                        leading.painter()
                            .layout_no_wrap((*label).to_owned(), FontId::proportional(mode_font), INK)
                            .size().x
                            + 37.0
                    })
                    .sum::<f32>()
                    + 4.0 * gap + 8.0
                    + if compact { 0.0 } else { 70.0 };
                let icon_mode_width = 3.0 * 34.0 + 4.0 * gap + 8.0;
                let mode_budget = (leading.available_width() - status_width - 80.0).max(0.0);
                let show_mode_text = !narrow && mode_budget >= text_mode_width;
                let mode_menu = mode_budget < icon_mode_width;
                let modes_width = if show_mode_text {
                    text_mode_width
                } else if !mode_menu {
                    icon_mode_width
                } else {
                    34.0 + 2.0 * gap + 8.0
                };
                let title = if self.document_name.is_empty() {
                    self.t("Untitled", "未命名")
                } else {
                    &self.document_name
                };
                let caption_size = if compact { 17.0 } else { 20.0 };
                let title_padding = 16.0;
                let full_title_width = leading
                    .painter()
                    .layout_no_wrap(title.to_owned(), FontId::proportional(caption_size), INK)
                    .size().x
                    + 2.0 * title_padding + 5.0;
                let title_width = (leading.available_width() - status_width - modes_width)
                    .clamp(0.0, full_title_width.min(300.0));
                if title_width >= 36.0 {
                    let button = leading
                        .scope(|ui| {
                            ui.spacing_mut().button_padding.x = title_padding;
                            ui.add_sized(
                                [title_width, 38.0],
                                egui::Button::new(RichText::new(title).size(caption_size))
                                    .truncate()
                                    .frame_when_inactive(false),
                            )
                        })
                        .inner;
                    let button = button.on_hover_text(title);
                    let arrow = button.rect.right_center() - Vec2::new(7.0, 0.0);
                    leading.painter().add(egui::Shape::convex_polygon(
                        [
                            Vec2::new(-3.5, -2.0),
                            Vec2::new(3.5, -2.0),
                            Vec2::new(0.0, 3.0),
                        ]
                        .map(|offset| arrow + offset)
                        .to_vec(),
                        INK,
                        Stroke::NONE,
                    ));
                    #[cfg(not(target_arch = "wasm32"))]
                    chrome::menu(&button)
                        .anchor(Rect::from_min_max(
                            button.rect.min,
                            egui::pos2(button.rect.right(), bar.bottom()),
                        ))
                        .show(|menu| self.project_menu(menu));
                    #[cfg(target_arch = "wasm32")]
                    chrome::menu(&button).show(|menu| {
                        menu.set_min_width(184.0);
                        if chrome::menu_row(
                            menu,
                            self.t("Open sample", "打开示例"),
                            "",
                            false,
                            self.session.is_some() && !self.busy,
                        )
                        .clicked()
                        {
                            menu.close();
                            self.run(ctx, Action::Demo);
                        }
                    });
                }
                if status_width > 0.0 {
                    let (status, color) = if self.dirty
                        || self.document_name == "Untitled.fm" && self.document_path.is_none()
                    {
                        (unsaved, MARKER)
                    } else {
                        (saved, INK)
                    };
                    leading.add_sized(
                        [status_width - gap, 38.0],
                        egui::Label::new(RichText::new(if !compact {
                                status
                            } else if color == MARKER {
                                "●"
                            } else {
                                "✓"
                            }).color(color).font(status_font)).truncate(),
                    ).on_hover_text(status);
                }
                vertical_rule(&mut leading, 34.0);
                if mode_menu {
                    let response = self.icon_button(
                        &mut leading,
                        if sheets { "sheet_pages" } else { "model" },
                        self.t("Switch workspace", "切换工作区"),
                        true,
                    );
                    chrome::menu(&response).show(|menu| {
                        menu.set_min_width(168.0);
                        for (_, label, action, selected) in modes {
                            let enabled = action.is_none_or(|action| self.enabled(action, ctx));
                            if chrome::menu_row(menu, label, "", selected, enabled).clicked() {
                                menu.close();
                                self.switch_workspace(ctx, action);
                            }
                        }
                    });
                } else {
                    if show_mode_text && !compact {
                        leading.add_space(20.0);
                        leading.spacing_mut().item_spacing.x += 7.0;
                        leading.spacing_mut().button_padding.x += 6.0;
                    }
                    for (icon, label, action, selected) in modes {
                        let enabled = action.is_none_or(|action| self.enabled(action, ctx));
                        let response =
                            self.caption_action(&mut leading, icon, label, enabled, show_mode_text);
                        if selected {
                            leading.painter().hline(
                                response.rect.left() + 3.0..=response.rect.right() - 3.0,
                                bar.top() + 11.0,
                                Stroke::new(2.0_f32, INK),
                            );
                        }
                        if response.clicked() {
                            self.switch_workspace(ctx, action);
                        }
                    }
                }
                let mut trailing = ui.new_child(
                    UiBuilder::new()
                        .id_salt("commands")
                        .max_rect(right)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if overflow {
                    let more = self.icon_button(
                        &mut trailing,
                        "panel_options",
                        self.t("More workspace actions", "更多工作台操作"),
                        true,
                    );
                    chrome::menu(&more).show(|ui| {
                        ui.set_min_width(200.0);
                        self.menu_item(ui, Action::Present);
                        self.menu_item(ui, Action::CopyPath);
                        self.workspace_exports(ui);
                        if chrome::menu_row(ui, self.t("中文", "English"), "", false, true)
                            .clicked()
                        {
                            ui.close();
                            self.switch_language();
                        }
                    });
                } else if trailing
                    .add(egui::Button::new(self.t("中文", "English")).frame_when_inactive(false))
                    .clicked()
                {
                    self.switch_language();
                }
                if !overflow {
                    vertical_rule(&mut trailing, 34.0);
                    let export = self.caption_action(
                        &mut trailing,
                        "file_export",
                        self.t("Export", "导出"),
                        self.session.is_some(),
                        !compact,
                    );
                    chrome::menu(&export).show(|ui| {
                        ui.set_min_width(204.0);
                        self.workspace_exports(ui);
                    });
                    let share = self.caption_action(
                        &mut trailing,
                        "share_model",
                        self.t("Share", "分享"),
                        self.session.is_some(),
                        !compact,
                    );
                    chrome::menu(&share).show(|ui| {
                        ui.set_min_width(204.0);
                        for action in [Action::CopyPath, Action::ExportModel] {
                            self.menu_item(ui, action);
                        }
                    });
                }
                if self
                    .icon_button(
                        &mut trailing,
                        "panel_browser",
                        Action::TogglePanel.label(self),
                        true,
                    )
                    .clicked()
                {
                    self.run(ctx, Action::TogglePanel);
                }
                if self
                    .icon_button(&mut trailing, "search", Action::Search.label(self), true)
                    .clicked()
                {
                    self.run(ctx, Action::Search);
                }
                #[cfg(windows)]
                {
                    let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                    let drag_band = bar.shrink2(Vec2::new(0.0, 6.0));
                    self.caption.set_drag_regions(
                        [
                            drag_band.with_max_x(brand_right),
                            drag_band
                                .with_min_x(leading.cursor().left())
                                .with_max_x(trailing.cursor().right()),
                        ],
                        ctx.pixels_per_point(),
                    );
                    self.window_controls(ui, bar, maximized);
                }
            });
    }

    fn workspace_exports(&mut self, ui: &mut Ui) {
        if self.sheets_active() {
            self.sheet_export_menu(ui);
        } else {
            for action in [
                Action::ExportImage,
                Action::ExportViewSvg,
                Action::ExportViewDxf,
                Action::ExportModel,
                Action::ExportVideo,
            ] {
                self.menu_item(ui, action);
            }
        }
    }

    fn switch_workspace(&mut self, ctx: &Context, action: Option<Action>) {
        if let Some(action) = action {
            self.run(ctx, action);
        } else if self.sheets_active() {
            self.close_sheets();
        }
    }

    #[cfg(windows)]
    fn window_controls(&mut self, ui: &mut Ui, bar: Rect, maximized: bool) {
        use egui::ViewportCommand;

        let left = bar.right() - 3.0 * chrome::WINDOW_BUTTON_SIZE.x;
        ui.painter().vline(
            left - 7.5,
            (bar.center().y - 17.0)..=(bar.center().y + 17.0),
            Stroke::new(1.0_f32, LINE),
        );
        let bounds = Rect::from_min_max(egui::pos2(left, bar.top()), bar.right_bottom());
        let mut controls = ui.new_child(
            UiBuilder::new()
                .id_salt("window_controls")
                .max_rect(bounds)
                .layout(Layout::left_to_right(Align::Center)),
        );
        controls.spacing_mut().item_spacing.x = 0.0;
        let (size_icon, size_label) = if maximized {
            ("window_restore", self.t("Restore", "还原"))
        } else {
            ("window_maximize", self.t("Maximize", "最大化"))
        };
        for (icon, label, command) in [
            (
                "window_minimize",
                self.t("Minimize", "最小化"),
                ViewportCommand::Minimized(true),
            ),
            (
                size_icon,
                size_label,
                ViewportCommand::Maximized(!maximized),
            ),
            (
                "window_close",
                self.t("Close", "关闭"),
                ViewportCommand::Close,
            ),
        ] {
            let close = matches!(command, ViewportCommand::Close);
            let enabled = !(close && self.busy);
            let response = controls
                .add_enabled_ui(enabled, |ui| {
                    ui.add_sized(
                        chrome::WINDOW_BUTTON_SIZE,
                        egui::Button::new("").frame(false),
                    )
                })
                .inner;
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label)
            });
            if response.hovered() || response.is_pointer_button_down_on() {
                let fill = if close {
                    egui::Color32::from_rgb(247, 218, 218)
                } else {
                    egui::Color32::from_rgb(222, 221, 218)
                };
                controls.painter().rect_filled(response.rect, 0, fill);
            }
            if response.has_focus() {
                controls.painter().rect_stroke(
                    response.rect,
                    0,
                    Stroke::new(1.0_f32, INK),
                    egui::StrokeKind::Inside,
                );
            }
            if let Some(image) = self.icons.image(icon, 19.0) {
                image.paint_at(
                    &controls,
                    Rect::from_center_size(response.rect.center(), Vec2::splat(19.0)),
                );
            }
            if response.on_hover_text(label).clicked() {
                if close {
                    self.request_document_action(ui.ctx(), DocumentAction::Close);
                } else {
                    ui.ctx().send_viewport_cmd(command);
                }
            }
        }
    }

    fn status(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(chrome::STATUS_HEIGHT)
            .frame(chrome::strip().inner_margin(egui::Margin::symmetric(18, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let value = self.value_label();
                    let controls_width = if let Some((label, _)) = &value {
                        ui.painter()
                            .layout_no_wrap((*label).to_owned(), FontId::proportional(16.0), MUTED)
                            .size()
                            .x
                            + 199.0
                            + 3.0 * ui.spacing().item_spacing.x
                    } else if self.tool == Tool::Tape {
                        152.0
                    } else {
                        0.0
                    };
                    let hint = if let Some(status) =
                        self.export_status().or_else(|| self.import_status(ctx))
                    {
                        status.to_owned()
                    } else if self.busy {
                        self.t("Working…", "正在处理…").to_owned()
                    } else if self.session.is_none() {
                        #[cfg(not(target_arch = "wasm32"))]
                        let started = self.projects.started();
                        #[cfg(target_arch = "wasm32")]
                        let started = false;
                        if started {
                            self.t("Open or create a project.", "打开或新建项目。")
                        } else {
                            self.t(
                                "Connect to the modeling service to start.",
                                "连接建模服务以开始。",
                            )
                        }
                        .to_owned()
                    } else {
                        if self.north.active {
                            self.north_hint()
                        } else {
                            self.tool_hint(chrome::narrow_workspace(ctx.content_rect().width()))
                        }
                    };
                    let (text, color) = self
                        .error
                        .as_ref()
                        .map_or((hint.as_str(), INK), |error| (error.as_str(), MARKER));
                    let hint_width =
                        (ui.available_width() - controls_width - ui.spacing().item_spacing.x)
                            .max(0.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(hint_width, 34.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(text).size(16.0).color(color))
                                    .truncate(),
                            )
                            .on_hover_text(text)
                        },
                    );
                    if self.tool == Tool::Tape {
                        self.tape_mode_control(ui);
                    } else if let Some((label, placeholder)) = value {
                        self.value_control(ui, label, &placeholder);
                    }
                });
            });
    }

    fn rail(&mut self, ctx: &Context) {
        let width = chrome::rail_width(self.chinese);
        let show_labels = chrome::sidebar_labels(
            ctx.content_rect().width(),
            self.imports.navigation.sidebar_labels,
        );
        egui::SidePanel::left("rail")
            .exact_width(width)
            .resizable(false)
            .frame(chrome::strip().inner_margin(chrome::rail_margin(ctx.content_rect().width())))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                chrome::tool_rail(
                    ui,
                    "workbench-tools",
                    Tool::RAIL.len(),
                    self.chinese,
                    |ui| {
                        for tool in Tool::RAIL {
                            let label = tool.label(self.chinese);
                            let response = ui.add_enabled(
                                self.enabled(Action::Tool(tool), ctx),
                                egui::Button::new("")
                                    .frame(false)
                                    .min_size(Vec2::splat(chrome::TOOL_TILE_SIDE)),
                            );
                            let selected = tool == self.tool && self.follow_me.is_none();
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    response.enabled(),
                                    selected,
                                    label,
                                )
                            });
                            chrome::paint_sidebar_tool(
                                ui,
                                &response,
                                selected,
                                &self.icons,
                                tool.icon(),
                                show_labels.then(|| (label, FontId::proportional(18.0))),
                            );
                            let hint = self.shortcuts.label(Action::Tool(tool), ui.ctx());
                            if chrome::sidebar_hint(response, hint, !show_labels).clicked() {
                                self.run(ctx, Action::Tool(tool));
                            }
                        }
                    },
                );
            });
    }

    fn switch_language(&mut self) {
        self.chinese = !self.chinese;
        self.imports.navigation.chinese = self.chinese;
        self.sheets.invalidate_preview();
        self.viewport.set_chinese(self.chinese);
        self.sync_view_geometry();
    }

    fn icon_button(&self, ui: &mut Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
        let button = if let Some(image) = self.icons.image(icon, 24.0) {
            egui::Button::image(image)
        } else {
            egui::Button::new(label)
        };
        let response = ui.add_enabled(
            enabled,
            button
                .min_size(Vec2::new(34.0, 32.0))
                .frame_when_inactive(false),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        response.on_hover_text(label)
    }

    fn caption_action(
        &self,
        ui: &mut Ui,
        icon: &str,
        label: &str,
        enabled: bool,
        text: bool,
    ) -> egui::Response {
        if !text {
            return self.icon_button(ui, icon, label, enabled);
        }
        let label_text = RichText::new(label).size(if ui.ctx().content_rect().width() < chrome::COMPACT_WIDTH { 16.0 } else { 17.0 });
        let button = if let Some(image) = self.icons.image(icon, 21.0) {
            egui::Button::image_and_text(image, label_text)
        } else {
            egui::Button::new(label_text)
        };
        ui.add_enabled(enabled, button.frame_when_inactive(false))
    }

    fn commands(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("commands")
            .exact_height(chrome::COMMAND_HEIGHT)
            .frame(chrome::strip())
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let cell = self.common_commands(ui, ctx);
                    if self.command_button(
                        ui, "zoom_extents", Action::FitModel.label(self),
                        self.enabled(Action::FitModel, ctx), cell,
                        &self.shortcuts.label(Action::FitModel, ctx),
                    ) {
                        self.run(ctx, Action::FitModel);
                    }
                    self.tools_menu(ui, cell);
                    self.view_layout_button(ui, cell);
                });
            });
    }

    fn common_commands(&mut self, ui: &mut Ui, ctx: &Context) -> f32 {
        ui.spacing_mut().item_spacing.x = 0.0;
        let width = ctx.content_rect().width();
        let cell: f32 = if chrome::narrow_workspace(width) { 65.0 }
            else if width < chrome::COMPACT_WIDTH { 66.0 } else { 76.0 };
        let cell = cell.min(((ui.available_width() - 52.0) / 8.0).max(44.0));
        ui.add_space(4.0);
        for (icon, action) in [
            ("new_file", Action::New),
            ("open_folder", Action::Open),
            ("save", Action::Save),
            ("undo", Action::Undo),
            ("redo", Action::Redo),
        ] {
            if action == Action::Undo {
                command_divider(ui);
            }
            if self.command_button(ui, icon, action.label(self), self.enabled(action, ctx),
                cell, &self.shortcuts.label(action, ctx)) {
                self.run(ctx, action);
            }
        }
        command_divider(ui);
        cell
    }

    fn command_dropdown(&self, ui: &mut Ui, icon: &str, label: &str, width: f32, enabled: bool) -> egui::Response {
        let response = ui.add_enabled(
            enabled,
            egui::Button::new("").frame_when_inactive(false)
                .min_size(Vec2::new(width, 46.0)),
        );
        let center = response.rect.center();
        if let Some(image) = self.icons.image(icon, 36.0) {
            image.paint_at(ui, Rect::from_center_size(center, Vec2::splat(36.0)));
        }
        let mark = response.rect.right_bottom() - Vec2::new(9.0, 10.0);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![mark + Vec2::new(-4.0, -2.0), mark + Vec2::new(4.0, -2.0), mark + Vec2::new(0.0, 3.0)],
            if enabled { INK } else { chrome::MUTED }, Stroke::NONE,
        ));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        response.on_hover_text(label)
    }

    fn command_button(
        &self,
        ui: &mut Ui,
        icon: &str,
        label: &str,
        enabled: bool,
        width: f32,
        shortcut: &str,
    ) -> bool {
        let button = self
            .icons
            .image(icon, 36.0)
            .map_or_else(|| egui::Button::new(label), egui::Button::image);
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.add_sized([width, 46.0], button.frame_when_inactive(false))
            })
            .inner;
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
        response
            .on_hover_text(if shortcut.is_empty() {
                label.to_owned()
            } else {
                format!("{label} ({shortcut})")
            })
            .clicked()
    }

    fn inspector_visible(&self, ctx: &Context) -> bool {
        self.inspector_open.unwrap_or(!chrome::narrow_workspace(ctx.content_rect().width()))
    }

    fn start_workspace(&mut self, ui: &mut Ui) {
        let center = ui.available_rect_before_wrap();
        ui.allocate_ui_with_layout(center.size(), Layout::top_down(Align::Center), |ui| {
            ui.add_space((center.height() * 0.35 - 25.0).max(0.0));
            if self.busy {
                ui.heading(self.t("Opening FORMO…", "正在打开 FORMO…"));
                ui.label(self.t("Connecting to the modeling service.", "正在连接建模服务。"));
                ui.spinner();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() || self.projects.started() && self.error.is_none() {
                if let Some(error) = &self.error {
                    ui.add(egui::Label::new(error).selectable(true).wrap());
                }
                ui.heading(self.t("Open a project", "打开项目"));
                ui.label(self.t(
                    "Open a FORMO project or create a model.",
                    "打开已有的 FORMO 工程，或新建模型。",
                ));
                ui.horizontal_centered(|ui| {
                    for action in [Action::Open, Action::New] {
                        if ui.button(action.label(self)).clicked() {
                            self.run(ui.ctx(), action);
                        }
                    }
                });
                return;
            }
            ui.heading(self.t(
                "Could not connect to the modeling service",
                "未能连接建模服务",
            ));
            ui.label(self.t(
                "Check the service connection, then try again.",
                "检查服务连接后重试。",
            ));
            if ui.button(self.t("Reconnect", "重新连接")).clicked() {
                self.connect(ui.ctx());
            }
            if let Some(error) = &self.error {
                ui.collapsing(self.t("Error details", "错误详情"), |ui| {
                    ui.add(egui::Label::new(error).selectable(true).wrap());
                });
            }
        });
    }

    fn view_strip(&mut self, ui: &mut Ui) {
        egui::TopBottomPanel::top("views")
            .exact_height(chrome::VIEW_STRIP_HEIGHT)
            .frame(chrome::strip().fill(PANEL).inner_margin(egui::Margin {
                left: 6,
                ..egui::Margin::ZERO
            }))
            .show_inside(ui, |ui| {
                let current = self
                    .presentation
                    .preview_view
                    .as_ref()
                    .or(self.current_view.as_ref());
                let active = self.views.iter().position(|view| Some(&view.id) == current);
                let (size, inset) = strip_typography(ui.available_width());
                let tab_font = |index| if Some(index) == active {
                    chrome::medium(size)
                } else {
                    FontId::proportional(size)
                };
                let ideal = self
                    .views
                    .iter()
                    .enumerate()
                    .map(|(index, view)| {
                        let font = tab_font(index);
                        let width = ui
                            .painter()
                            .layout_no_wrap(view.name.clone(), font, INK)
                            .size()
                            .x;
                        (width.ceil() + 2.0 * (inset + 1.0)).clamp(66.0, 220.0)
                    })
                    .collect::<Vec<_>>();
                let (visible, overflow) = scene_tab_widths(&ideal, active, ui.available_width());
                let mut picked = None;
                let mut new_scene = false;
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (index, width) in visible.into_iter().enumerate() {
                        let view = &self.views[index];
                        if width <= 0.0 {
                            continue;
                        }
                        let current = Some(index) == active;
                        let font = tab_font(index);
                        let paper = ui.painter().add(egui::Shape::Noop);
                        let tab = ui
                            .push_id(&view.id, |ui| {
                                ui.spacing_mut().button_padding.x = inset;
                                ui.add_enabled_ui(!self.busy, |ui| {
                                    ui.add_sized(
                                        [width, chrome::VIEW_STRIP_HEIGHT],
                                        egui::Button::new(RichText::new(&view.name).font(font))
                                            .frame(false)
                                            .truncate(),
                                    )
                                })
                                .inner
                            })
                            .inner;
                        tab.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                tab.enabled(),
                                current,
                                &view.name,
                            )
                        });
                        ui.painter()
                            .set(paper, chrome::horizontal_control_background(&tab, tab.rect, current));
                        let tab = tab.on_hover_text(&view.name);
                        if tab.clicked() {
                            picked = Some(view.id.clone());
                        }
                        chrome::context_menu(&tab).show(|ui| self.composition_menu(ui));
                    }
                    if !overflow.is_empty() {
                        let button = self.icon_button(
                            ui,
                            "panel_options",
                            self.t("More scenes", "更多场景"),
                            !self.busy,
                        );
                        chrome::menu(&button).show(|ui| {
                            ui.set_width((ui.ctx().content_rect().width() - 36.0).clamp(190.0, 360.0));
                            egui::ScrollArea::vertical()
                                .max_height(chrome::menu_list_height(
                                    ui.ctx().content_rect().height() * 0.5,
                                ))
                                .show(ui, |ui| {
                                    for index in overflow {
                                        let view = &self.views[index];
                                        let row = chrome::menu_row(
                                            ui,
                                            &view.name,
                                            "",
                                            Some(index) == active,
                                            !self.busy,
                                        );
                                        if row.gained_focus() {
                                            row.scroll_to_me(None);
                                        }
                                        if row.on_hover_text(&view.name).clicked() {
                                            picked = Some(view.id.clone());
                                            ui.close();
                                        }
                                    }
                                });
                        });
                    }
                    let action = Action::NewScene;
                    new_scene = self
                        .icon_button(
                            ui,
                            "plus",
                            action.label(self),
                            self.enabled(action, ui.ctx()),
                        )
                        .clicked();
                });
                if let Some(id) = picked {
                    self.show_scene(ui.ctx(), &id);
                } else if new_scene {
                    self.run(ui.ctx(), Action::NewScene);
                }
            });
    }

    fn keyboard(&mut self, ctx: &Context) {
        let control_press = crate::CONTROL_PRESS.replace(false);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.request_document_action(ctx, DocumentAction::Close);
            }
        }
        let editing_text = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        #[cfg(not(target_arch = "wasm32"))]
        if self.plugin_keyboard(ctx, editing_text) {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.walkthrough_keyboard(
            ctx,
            !editing_text && !self.document_modal() && !self.delivery.modal()
                && self.dialog.is_none() && self.confirm.is_none() && !self.tools_open
                && !self.busy && !egui::Popup::is_any_open(ctx),
        );
        if self.confirm.is_none()
            && !self.delivery.modal()
            && !self.document_modal()
            && self.dialog.is_none()
            && self.shortcuts.consume_search(ctx, editing_text)
        {
            self.run(ctx, Action::Search);
            return;
        }
        if self.document_modal() || self.sheet_keyboard(ctx) {
            return;
        }
        if self.tools_open || self.dialog.is_some() || self.delivery.modal() {
            return;
        }
        if self.confirm.is_none() && !self.busy
            && self.precise_scale.as_ref().is_some_and(|state| state.field_focused)
        {
            let os = ctx.os();
            let action = ctx.input_mut(|input| {
                self.shortcuts.consume(input, os, |action| matches!(action, Action::Undo | Action::Redo))
            });
            if let Some(action) = action {
                self.run(ctx, action);
                return;
            }
            if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.cancel_precise_scale();
                return;
            }
        }
        if editing_text || self.confirm.is_some() || self.busy {
            self.control_tap.consume_hold(ctx.input(|i| i.modifiers.ctrl));
            return;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if !popup_open && self.tracing_path() && self.trace_keyboard(ctx) {
            return;
        }
        let os = ctx.os();
        let action = ctx.input_mut(|input| {
            // A single tap can arm a face cut before the first point.
            // Require a real release so Ctrl-click and Ctrl+Z never toggle it.
            let cut = self.tool == Tool::Line && self.is_native()
                && matches!(self.gesture, Gesture::Idle)
                && self.selected.len() == 1 && self.hidden_selection.is_empty();
            if (cut || matches!(
                self.tool,
                Tool::Tape | Tool::Move | Tool::Extrude | Tool::Scale | Tool::Bevel | Tool::Flip
                    | Tool::Rotate | Tool::Protractor | Tool::Rectangle | Tool::Circle
            )) && !self.tools_open && !popup_open && input.focused
            {
                let toggled = if cut || matches!(self.tool, Tool::Tape | Tool::Extrude | Tool::Bevel) {
                    self.control_tap.released(control_press, input.modifiers, &input.events)
                } else {
                    self.control_tap.press_changed(control_press, input.modifiers, &input.events)
                };
                if toggled && !self.gesture.linked() {
                    if self.tool == Tool::Tape {
                        self.change_tape_mode();
                    } else if self.tool == Tool::Bevel {
                        self.bevel.step_measure();
                    } else {
                        self.alternate_mode = !self.alternate_mode;
                    }
                }
            } else {
                self.control_tap = Default::default();
            }
            if self.tool.has_plane() && !popup_open && input.focused
                && !self.tools_open && self.annotation_viewport_tool().is_none()
                && !self.paste_pending && !self.component_placement_active()
            {
                self.plane_input(input);
            }
            if matches!(self.tool, Tool::Line | Tool::Move | Tool::Flip)
                && !matches!(self.gesture, Gesture::MoveBoundary { .. })
                && !popup_open
                && input.focused
                && input.modifiers == egui::Modifiers::NONE
                && !self.paste_pending
                && self.annotation_viewport_tool().is_none()
                && !self.component_placement_active()
            {
                use crate::viewport::ModelAxis;
                input.events.retain(|event| {
                    let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        ..
                    } = event
                    else {
                        return true;
                    };
                    let axis = match key {
                        Key::ArrowRight => ModelAxis::X,
                        Key::ArrowLeft => ModelAxis::Y,
                        Key::ArrowUp => ModelAxis::Z,
                        _ => return true,
                    };
                    if !repeat {
                        self.viewport.axis_lock =
                            (self.viewport.axis_lock != Some(axis)).then_some(axis);
                    }
                    false
                });
            }
            if self.tool == Tool::Scale {
                if input.focused
                    && input.modifiers.shift
                    && !self.shift_down
                    && !input.modifiers.ctrl
                {
                    self.scale_uniform = !self.scale_uniform;
                }
                self.shift_down = input.modifiers.shift;
            }
            if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
                if self.cancel_divider_drag() {
                    return None;
                }
                if popup_open {
                    return None;
                }
                if self.cancel_precise_scale() {
                    return None;
                }
                if self.follow_me.take().is_some() {
                    self.error = None;
                    return None;
                }
                if self.reference_image.active() {
                    self.set_tool(Tool::Select);
                    return None;
                }
                if self.north.active {
                    if self.north.center.take().is_none() {
                        self.set_tool(Tool::Select);
                    }
                    self.value_text.clear();
                    self.error = None;
                    return None;
                }
                if self.cancel_solid_tools() {
                    return None;
                }
                if self.cancel_texture_position() {
                    return None;
                }
                if self.join_segments.close() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.walkthrough.close() {
                    return None;
                }
                if self.tool == Tool::Freehand && self.viewport.cancel_freehand() {
                    return None;
                }
                #[cfg(windows)]
                if self.close_photo_draft() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.cancel_terrain_placement() {
                    return None;
                }
                if matches!(self.tool, Tool::Zoom | Tool::ZoomWindow)
                    && self.viewport.cancel_navigation()
                {
                    return None;
                }
                if self.cancel_component_placement() {
                    return None;
                }
                if self.cancel_solid_text_placement() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.close_blender_preview() {
                    return None;
                }
                if self.cancel_annotation() {
                    return None;
                }
                if self.tool == Tool::Bevel {
                    self.set_tool(Tool::Select);
                    return None;
                }
                if self.tool == Tool::Flip {
                    if self.viewport.axis_lock.take().is_none() {
                        self.set_tool(Tool::Select);
                    }
                    return None;
                }
                // Cancel an armed copy, keep-base or cut before clearing the selection.
                let armed = self.alternate_mode
                    && matches!(self.tool, Tool::Rotate | Tool::Move | Tool::Extrude | Tool::Line);
                self.clear_single_use_mode();
                if armed && matches!(self.gesture, Gesture::Idle)
                    && !self.viewport.has_model_press() && !self.plane.locked()
                    && self.viewport.axis_lock.is_none()
                {
                    return None;
                }
                if self.tool.has_plane() {
                    let active = self.plane.locked() || self.viewport.has_model_press()
                        || !matches!(self.gesture, Gesture::Idle);
                    self.plane = Default::default();
                    if active {
                        self.viewport.cancel_model_press();
                        self.viewport.axis_lock = None;
                        self.gesture = Gesture::Idle;
                        self.transform_preview = None;
                        self.value_point = None;
                        self.value_text.clear();
                        self.error = None;
                        return None;
                    }
                }
                if self.cancel_transform() {
                    return None;
                }
                if self.camera_open {
                    self.camera_open = false;
                    return None;
                }
                if !self.value_text.is_empty() && matches!(self.tool, Tool::Line | Tool::Move) {
                    self.value_text.clear();
                    return None;
                }
                if self.viewport.axis_lock.take().is_some() {
                    return None;
                }
                if self.paste_pending {
                    self.paste_pending = false;
                } else if !matches!(self.gesture, Gesture::Idle) {
                    self.gesture = Gesture::Idle;
                    self.error = None;
                } else if !self.edit_path.is_empty() {
                    return Some(Action::LeaveGroup);
                } else {
                    return Some(Action::SelectNone);
                }
                return None;
            }
            if self.value_label().is_some() {
                input.events.retain(|event| {
                    if let egui::Event::Text(text) = event
                        && text.starts_with(|ch: char| {
                            ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.')
                        })
                    {
                        self.value_text.push_str(text);
                        self.value_focus = true;
                        return false;
                    }
                    true
                });
            }
            let action = self.shortcuts.consume(input, os, |action| action != Action::Search)?;
            // Keyboard handling precedes both the object tree and viewport
            // selection in this frame. Don't edit last frame's objects.
            let effective = if action == Action::RepeatLast { self.last_repeatable } else { Some(action) };
            if self.is_native()
                && matches!(effective, Some(Action::MakeGroup | Action::Explode))
                && input.events.iter().any(|e| matches!(e, egui::Event::PointerButton { .. }))
            {
                self.error = Some(self.t(
                    "Finish selecting, then group or ungroup again.",
                    "请先完成选择，再执行建组或解组。",
                ).into());
                return None;
            }
            Some(action)
        });
        if self.join_segments.open
            && !popup_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter))
        {
            self.apply_join_segments(ctx);
            return;
        }
        if self.texture_position.open()
            && !popup_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter))
        {
            self.finish_texture_position(ctx);
            return;
        }
        if self.tool == Tool::Bevel
            && !popup_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Enter))
        {
            self.apply_bevel(ctx);
            return;
        }
        if let Some(action) = action {
            self.run(ctx, action);
        }
    }

    fn document_modal(&self) -> bool {
        #[cfg(windows)]
        if self.ndof_modal() {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.recovery_modal() || self.extensions_modal() || self.site_modal() || self.workspaces_modal()
            || self.local_mcp_modal() || self.python_console_modal() || self.bim_delivery_modal() {
            return true;
        }
        self.units_modal()
            || self.materials_modal()
            || self.sheets_modal()
            || self.styles_modal()
            || self.solid_text_modal()
            || self.model_info_modal()
            || self.about_modal()
            || self.vector_export.is_some()
            || self.import_modal()
    }
}

// Keep small picks allocation-free. For a bulk edit index this snapshot once,
// preserving input order and allowing repeated IDs on the service path.
fn id_membership<'a>(
    ids: impl Iterator<Item = &'a String> + Clone,
    lookups: usize,
) -> impl Fn(&String) -> bool {
    let index = (lookups > 16).then(|| ids.clone().collect::<std::collections::HashSet<_>>());
    move |id| match &index {
        Some(index) => index.contains(id),
        None => ids.clone().any(|candidate| candidate == id),
    }
}

#[cfg(test)]
#[test]
fn selection_membership_agrees_for_single_and_bulk_picks() {
    let objects = ["post", "柱", "post"].map(str::to_owned);
    let edges = ["line"].map(str::to_owned);
    for checks in [0, 1, 16, 17, 50_000] {
        let current = id_membership(objects.iter().chain(&edges), checks);
        assert!(objects.iter().chain(&edges).all(&current));
        assert!(!current(&"removed".to_owned()));
        assert!(!current(&"Post".to_owned()));
    }
}

/// Use the canvas width: opening the inspector can halve the space for tabs.
fn strip_typography(width: f32) -> (f32, f32) {
    if width < 480.0 {
        (16.0, 8.0)
    } else if width < 960.0 {
        (17.0, 13.0)
    } else {
        (18.0, 17.0)
    }
}

/// Keep the current scene and both controls inside the strip at every width.
fn scene_tab_widths(ideal: &[f32], active: Option<usize>, width: f32) -> (Vec<f32>, Vec<usize>) {
    if ideal.iter().sum::<f32>() + 36.0 <= width {
        return (ideal.to_vec(), Vec::new());
    }
    let mut room = (width - 72.0).max(0.0);
    let mut visible = vec![0.0; ideal.len()];
    if let Some(index) = active {
        visible[index] = ideal[index].min(room);
        room = if width < 480.0 { 0.0 } else { room - visible[index] };
    }
    let mut overflow = Vec::new();
    for (index, size) in ideal.iter().copied().enumerate() {
        if Some(index) == active && visible[index] > 0.0 {
            continue;
        }
        if size <= room {
            visible[index] = size;
            room -= size;
        } else {
            // Keep a contiguous prefix and the active tab. Never skip an earlier long
            // title to substitute a shorter tab from later in the document.
            room = 0.0;
            overflow.push(index);
        }
    }
    (visible, overflow)
}

#[cfg(test)]
#[test]
fn scene_strip_reserves_both_controls_and_keeps_the_last_scene_visible() {
    assert_eq!(
        scene_tab_widths(&[137.0, 143.0, 104.0], Some(0), 320.0),
        (vec![137.0, 0.0, 0.0], vec![1, 2])
    );
    assert_eq!(
        scene_tab_widths(&[109.0, 112.0, 90.0], Some(1), 320.0),
        (vec![0.0, 112.0, 0.0], vec![0, 2])
    );
    let sizes = [136.0, 119.0, 105.0, 220.0];
    assert_eq!(
        scene_tab_widths(&sizes, Some(3), 680.0),
        (sizes.to_vec(), vec![])
    );
    assert_eq!(
        scene_tab_widths(&sizes, Some(3), 313.0),
        (vec![0.0, 0.0, 0.0, 220.0], vec![0, 1, 2])
    );
    assert_eq!(
        scene_tab_widths(&sizes, Some(3), 192.0),
        (vec![0.0, 0.0, 0.0, 120.0], vec![0, 1, 2])
    );
}

impl eframe::App for Workbench {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        PAPER.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        // Observe cancellation before any shortcut or dialog consumes Escape.
        #[cfg(not(target_arch = "wasm32"))]
        self.check_pending_tool(ctx);
        let narrow = chrome::narrow_workspace(ctx.content_rect().width());
        if self.narrow_layout != narrow {
            // Reopening a compact inspector should not change the regular workspace.
            std::mem::swap(&mut self.inspector_open, &mut self.other_inspector_open);
            self.narrow_layout = narrow;
        }
        let render = _frame.wgpu_render_state();
        #[cfg(target_arch = "wasm32")]
        if let Some(initial_session) = self.initial_session.take() {
            initial_session.attach(self.client.0.clone(), ctx.clone());
        }
        self.received(ctx, render);
        #[cfg(target_arch = "wasm32")]
        self.heading_fonts.poll(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if self.session.is_none() {
            // Let the loading UI draw before creating the desktop pipelines.
            if self.busy
                && !self.projects.started()
                && ctx.cumulative_frame_nr() > 0
                && let Some(render) = render
            {
                self.sync_single_gpu_pane(Some(render), true);
                self.viewport.sync_connecting_gpu(render, true);
            } else {
                self.sync_gpu_panes(render, [false; 4]);
            }
        }
        #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
        self.tick_view_benchmark(ctx, _frame.info().cpu_usage, render);
        self.poll_components(ctx);
        self.poll_materials(ctx);
        self.poll_appearance(ctx);
        self.poll_sheets(ctx);
        self.poll_units(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_walkthrough();
        self.poll_imports(ctx);
        self.poll_drafting(ctx);
        self.poll_entity_properties(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_solid_inspector(ctx);
        self.accept_file_drop(ctx);
        #[cfg(windows)]
        self.poll_ndof(ctx);
        self.poll_shortcuts(ctx);
        self.poll_solid_check();
        self.poll_texture_position();
        self.poll_reference_image();
        self.poll_join_segments();
        self.capture_shortcut(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.poll_project_recovery(ctx);
            self.poll_bim(ctx);
            self.poll_bim_delivery(ctx);
            self.poll_terrain(ctx);
            self.poll_site(ctx);
            self.poll_extensions(ctx);
            self.poll_workspaces(ctx);
        }
        #[cfg(windows)]
        {
            self.poll_photo_match(ctx);
            self.sync_photo_view(ctx);
            let pose = self.viewport.camera_pose();
            let photo = self.photo_layer().and_then(|layer| {
                if !layer
                    .camera
                    .as_ref()
                    .is_some_and(|camera| pose.same_framing(camera))
                {
                    return None;
                }
                Some(crate::viewport::PhotoBackdrop {
                    texture: layer.texture.clone(),
                    image: layer.image.clone()?,
                    aspect: layer.aspect,
                    front: layer.front,
                    opacity: layer.opacity,
                    show_model: layer.show_model,
                })
            });
            self.viewport.set_photo_backdrop(photo);
        }
        self.delivery_received(ctx);
        self.poll_presentation(ctx);
        if self.presentation_ui(ctx, render) {
            #[cfg(not(target_arch = "wasm32"))]
            self.poll_plugin_observers(ctx);
            #[cfg(not(target_arch = "wasm32"))]
            if self.plugin_tool_active() {
                self.set_tool(Tool::Select);
            }
            tool_cursor::set(ctx, None);
            #[cfg(windows)]
            self.discard_ndof_motion();
            return;
        }
        self.keyboard(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_plugin_tool(ctx);
        self.header(ctx);
        let mut cursor = None;
        if !self.sheet_workspace(ctx) {
            self.status(ctx);
            self.rail(ctx);
            self.commands(ctx);
            self.inspector(ctx);
            #[cfg(not(target_arch = "wasm32"))]
            self.terrain_dock(ctx);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(CANVAS))
                .show(ctx, |ui| {
                    self.view_strip(ui);
                    if self.session.is_none() {
                        #[cfg(target_arch = "wasm32")]
                        if let Some(render) = render {
                            self.viewport.sync_connecting_gpu(render, self.busy);
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if !self.busy || self.projects.started() {
                            self.sync_gpu_panes(render, [false; 4]);
                        }
                        self.start_workspace(ui);
                        return;
                    }
                    #[cfg(windows)]
                    if self.photo_match_canvas(ui, render) {
                        return;
                    }
                    let playback = self.scene_playback_source();
                    if let Some(source) = &playback
                        && !(self.has_multiple_views() && self.scene_transition_active())
                    {
                        self.sync_single_gpu_pane(render, source.shows_model());
                        self.viewport.show_capture_source(ui, source);
                        return;
                    }
                    let panes = ui.available_rect_before_wrap();
                    cursor = self.model_panes(ui, playback.as_ref(), render)
                        .filter(|_| ctx.pointer_hover_pos().is_some_and(|p| panes.contains(p)))
                        .and_then(|kind| self.tool_cursor(ctx, kind));
                });
        } else {
            self.sync_gpu_panes(render, [false; 4]);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.finish_plugin_input(ctx);
        tool_cursor::set(ctx, cursor);
        self.search_commands(ctx);
        self.dialogs(ctx);
        self.solid_text_dialog(ctx);
        self.model_info_dialog(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.poll_blender(ctx);
            self.poll_local_mcp(ctx);
            self.local_mcp_dialog(ctx);
            self.python_console_dialog(ctx);
            self.poll_assistant(ctx);
            self.poll_plugin_observers(ctx);
        }
        self.about_dialog(ctx);
        self.poll_bevel(ctx);
        self.capture_shortcut(ctx);
        self.annotation_dialog(ctx);
        self.drafting_dialog(ctx);
        self.styles_dialog(ctx);
        self.units_dialog_ui(ctx);
        self.import_dialogs(ctx);
        #[cfg(windows)]
        {
            self.ndof_dialog(ctx);
            self.discard_ndof_motion();
        }
        self.material_dialog(ctx);
        self.delivery_dialog(ctx);
        self.vector_dialog(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.recovery_dialog(ctx);
            self.extension_dialog(ctx);
            self.site_dialog(ctx);
            self.bim_delivery_dialog(ctx);
            self.workspace_dialog(ctx);
        }
        if let Some(action) = self.confirm {
            if ctx.input(|input| input.key_pressed(Key::Escape)) {
                self.cancel_document_confirmation();
                return;
            }
            chrome::modal(ctx, "unsaved", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 410.0));
                chrome::dialog_title(ui, self.t("Unsaved changes", "有未保存的更改"));
                ui.label(format!(
                    "{} {}",
                    self.t("Save changes to", "保存更改至"),
                    self.document_name
                ));
                chrome::dialog_actions(ui, |ui| {
                    if ui
                        .add(chrome::dialog_primary(self.t("Save", "保存")))
                        .clicked()
                    {
                        self.confirm = None;
                        self.after_save = Some(action);
                        self.save(ctx, api::SaveMode::Current);
                    }
                    if ui
                        .add(chrome::dialog_secondary(
                            self.t("Discard changes", "放弃更改"),
                        ))
                        .clicked()
                    {
                        self.confirm = None;
                        #[cfg(not(target_arch = "wasm32"))]
                        if matches!(action, DocumentAction::Close) {
                            self.discard_active_project();
                        }
                        self.apply_document_action(ctx, action);
                    }
                    if ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked()
                    {
                        self.cancel_document_confirmation();
                    }
                });
            });
        }
    }
}

impl Workbench {
    fn cancel_document_confirmation(&mut self) {
        self.confirm = None;
        #[cfg(target_arch = "wasm32")]
        {
            self.picked_web_model = None;
        }
    }
}

fn vertical_rule(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0, LINE);
}

fn command_divider(ui: &mut Ui) {
    let gap = if chrome::narrow_workspace(ui.ctx().content_rect().width()) { 8.0 } else { 11.0 };
    ui.add_space(gap);
    vertical_rule(ui, 36.0);
    ui.add_space(gap);
}
