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
    chrome::{self, Icons},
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
#[cfg(not(target_arch = "wasm32"))]
#[path = "native_clipboard.rs"]
mod native_clipboard;
#[path = "batch_rename.rs"]
mod batch_rename;
#[path = "annotations.rs"]
pub(crate) mod annotations;
#[path = "north.rs"]
mod north;
#[path = "reference_image.rs"]
mod reference_image;
#[cfg(not(target_arch = "wasm32"))]
#[path = "scale_figure.rs"]
pub(crate) mod scale_figure;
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
#[cfg(not(target_arch="wasm32"))]
pub(crate) use document_preferences::GroupPreferences;
#[path = "entity_properties.rs"]
mod entity_properties;
#[cfg(not(target_arch = "wasm32"))]
#[path = "extensions.rs"]
mod extensions;
#[path = "imports.rs"]
mod imports;
#[path = "inspector.rs"]
mod inspector;
#[path = "layer_filter.rs"]
mod layer_filter;
#[path = "outliner_filter.rs"]
mod outliner_filter;
#[cfg(not(target_arch = "wasm32"))]
#[path = "outliner_instances.rs"]
mod outliner_instances;
#[path = "outliner_order.rs"]
mod outliner_order;
#[path = "object_isolation.rs"]
mod object_isolation;
#[path = "layer_order.rs"]
mod layer_order;
#[cfg(not(target_arch = "wasm32"))]
#[path = "layer_template.rs"]
mod layer_template;
#[path = "join_segments.rs"]
pub(crate) mod join_segments;
#[path = "materials.rs"]
mod materials;
#[path = "modeling_tools.rs"]
mod modeling_tools;
#[cfg(all(test, not(target_arch = "wasm32"), feature = "standalone", feature = "qa-benchmark"))]
#[path = "selection_input_tests.rs"]
mod selection_input_tests;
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
#[cfg(not(target_arch = "wasm32"))]
#[path = "tool_rail.rs"]
mod tool_rail;
#[path = "solid_tools.rs"]
mod solid_tools;
#[path = "solid_text.rs"]
mod solid_text;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use solid_text::line_glyphs;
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
use modeling_tools::{DrawnProfile, Gesture, TapeMode, Tool};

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

// Signed corrections always refer to the original gesture, even after
// reversing a copy or changing the count several times.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
enum CopyDirection {
    Linear(glam::DVec3),
    Angular(f64),
}

struct ArraySeed {
    command: Value,
    // Only newly created independent placements can survive an append as
    // whole selections. Never use a welded owner or the live selection.
    #[cfg(not(target_arch = "wasm32"))]
    copies: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    guide_copies: std::ops::Range<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    direction: Option<CopyDirection>,
    // The original M base survives welding, count changes and replacements.
    #[cfg(not(target_arch = "wasm32"))]
    move_base: Option<[f64; 3]>,
    // Changed rows may only be used through confirmed history replay.
    #[cfg(not(target_arch = "wasm32"))]
    rebuild: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pasted: bool,
    #[cfg(not(target_arch = "wasm32"))]
    frozen: Option<std::sync::Arc<formo_core::model::GeometryClip>>,
    // Keep immutable pick data only for the original sources, even when a
    // replacement shrinks a weld. A prior array is never itself a source.
    #[cfg(not(target_arch = "wasm32"))]
    originals:
        std::sync::Arc<std::collections::HashMap<String, formo_core::model::display::PickSource>>,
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
    #[cfg(any(target_arch = "wasm32", test))]
    picked_web_model: Option<api::PickedFile>,
    #[cfg(any(target_arch = "wasm32", test))]
    pending_download: Option<(u64, PathBuf)>,
    saving_document: Option<DocumentStamp>,
    document_edits: DocumentEdits,
    after_save: Option<DocumentAction>,
    closing: bool,
    #[cfg(not(target_arch = "wasm32"))]
    projects: projects::Projects,
    #[cfg(not(target_arch = "wasm32"))]
    workspaces: workspaces::Workspaces,
    objects: Vec<Object>,
    // Built only when an owner is selected. Placement patches update rows
    // in place, while a new object table may change every row index.
    #[cfg(not(target_arch = "wasm32"))]
    layer_owner_rows: std::sync::OnceLock<std::collections::HashMap<String, usize>>,
    outliner_groups: Vec<api::OutlinerGroup>,
    materials: Vec<Material>,
    material_library: materials::Materials,
    selected: Vec<String>,
    // Owner IDs remain available to object tools. This is the precise
    // selection within one native drawing, discarded on any revision change.
    part_selection: Option<std::sync::Arc<crate::viewport::PartSelection>>,
    selected_guides: crate::viewport::GuideSelection,
    hidden_selection: Vec<String>,
    focused_object: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    outliner_row: Option<(egui::Id, String)>,
    #[cfg(not(target_arch = "wasm32"))]
    outliner_anchor: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    outliner_step: Option<(Key, bool)>,
    editable_edges: Vec<String>,
    edit_path: Vec<String>,
    edit_instances: Option<usize>,
    group_click: Option<(String, egui::Pos2, f64)>,
    deferred_hover: Option<egui::Pos2>,
    can_undo: bool,
    can_unhide_last: bool,
    can_unhide_all: bool,
    can_redo: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pending_layer_removal: Option<(String, String)>,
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
    #[cfg(not(target_arch = "wasm32"))]
    clip: Option<native_clipboard::Clip>,
    #[cfg(not(target_arch = "wasm32"))]
    pending_cut: Option<(u64, Box<native_clipboard::Clip>)>,
    dirty: bool,
    busy: bool,
    error: Option<String>,
    command_notice: Option<(f64, String)>,
    chinese: bool,
    inspector_open: Option<bool>,
    other_inspector_open: Option<bool>,
    narrow_layout: bool,
    panel: Panel,
    focus_outliner: bool,
    search: String,
    outliner_filter: outliner_filter::Filter,
    tree_order: outliner_order::TreeOrder,
    object_isolation: object_isolation::Isolation,
    layer_search: String,
    layer_filter: layer_filter::LayerFilter,
    #[cfg(not(target_arch = "wasm32"))]
    layer_usage: formo_core::model::LayerUsage,
    layer_rows: inspector::LayerRows,
    layer_order: layer_order::LayerOrder,
    #[cfg(not(target_arch = "wasm32"))]
    layer_template: Option<layer_template::Pending>,
    layer_isolation: inspector::LayerIsolation,
    layers: Vec<Layer>,
    layer_folders: Vec<formo_api::LayerFolder>,
    active_layer: String,
    views: Vec<SavedView>,
    scene_browser: scene_browser::SceneBrowser,
    tool: Tool,
    rail_tools: Vec<Tool>,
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
    array_seed: Option<ArraySeed>,
    tools_open: bool,
    command_search: String,
    focus_commands: bool,
    command_choice: usize,
    command_composing: bool,
    command_return_focus: Option<egui::Id>,
    value_invalid: bool,
    dialog: Option<Dialog>,
    paint_material: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    paint_sample: Option<(String, formo_core::model::textures::Sample)>,
    paint_default: bool,
    paint_edges: bool,
    paint_sample_armed: bool,
    paint_sample_press: bool,
    tape_mode: TapeMode,
    tape_hover_requested: bool,
    control_tap: tool_cursor::ModifierTap,
    line_inference: crate::viewport::LineInference,
    line_locks: crate::viewport::LineLocks,
    alt_tap: tool_cursor::ModifierTap,
    #[cfg(not(target_arch = "wasm32"))]
    rotating_from_move: bool,
    alternate_mode: bool,
    // Keep an unavailable copy armed until Ctrl or Esc, never fall back to moving originals.
    part_copy_blocked: bool,
    plane: modeling_tools::DrawingPlane,
    scale_uniform: bool,
    shift_down: bool,
    pending_segment: Option<modeling_tools::SegmentInput>,
    last_drawing: Option<(String, DrawnProfile)>,
    circle_sides: usize,
    polygon_sides: usize,
    arc_segments: usize,
    value_text: String,
    value_focus: bool,
    pending_value: Option<(u64, &'static str, String)>,
    confirmed_value: Option<(&'static str, String)>,
    value_point: Option<crate::viewport::PlaneAnchor>,
    value_eye: [f32; 3],
    value_offset: f32,
    value_extrusion: f64,
    last_pull: Option<f64>,
    last_offset: Option<f64>,
    current_view: Option<String>,
    confirm: Option<DocumentAction>,
}

impl Workbench {
    // Project contents can be opened under a nonstandard extension. Protect
    // their paths, including inactive tabs, when exporting unrelated data.
    fn export_protected_paths(&self) -> Vec<PathBuf> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut paths = self.projects.inactive_paths();
            paths.extend(self.document_path.iter().chain(&self.pending_open_path).cloned());
            paths
        }
        #[cfg(target_arch = "wasm32")]
        Vec::new()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn standalone(
        cc: &eframe::CreationContext<'_>,
        open: Option<PathBuf>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, "native:".into())?;
        app.native = Some(Default::default());
        app.load_tool_rail();
        app.layer_order.load();
        if let Some(render) = &cc.wgpu_render_state {
            let info = render.adapter.get_info();
            eprintln!("FORMO standalone · {:?} · {:?} · {}", info.backend, info.device_type, info.name);
        }
        app.switch_language();
        app.load_native_preferences(&cc.egui_ctx);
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
    fn native_snapshot(&mut self, ctx: &Context, job: crate::native::Job, update: Update) -> u64 {
        self.begin();
        let copies = match &self.pending_gesture {
            Some(Gesture::CopyCommitted(seed)) => Some((
                seed.command["first_copy_revision"].as_str().map(str::to_owned),
                seed.command["array"].as_i64().unwrap_or(1).unsigned_abs() as usize,
            )),
            _ => None,
        };
        self.modeling.native_snapshot(
            self.native.as_ref().expect("native owner").clone(),
            job,
            copies,
            self.viewport.slot(),
            update,
            self.client.0.clone(),
            ctx.clone(),
        )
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
            #[cfg(any(target_arch = "wasm32", test))]
            picked_web_model: None,
            #[cfg(any(target_arch = "wasm32", test))]
            pending_download: None,
            saving_document: None,
            document_edits: DocumentEdits::default(),
            after_save: None,
            closing: false,
            #[cfg(not(target_arch = "wasm32"))]
            projects: projects::Projects::default(),
            #[cfg(not(target_arch = "wasm32"))]
            workspaces: workspaces::Workspaces::default(),
            objects: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            layer_owner_rows: Default::default(),
            outliner_groups: Vec::new(),
            materials: Vec::new(),
            material_library: materials::Materials::default(),
            selected: Vec::new(),
            hidden_selection: Vec::new(),
            focused_object: None,
            #[cfg(not(target_arch = "wasm32"))]
            outliner_row: None,
            #[cfg(not(target_arch = "wasm32"))]
            outliner_anchor: None,
            #[cfg(not(target_arch = "wasm32"))]
            outliner_step: None,
            editable_edges: Vec::new(),
            edit_path: Vec::new(),
            edit_instances: None,
            group_click: None,
            deferred_hover: None,
            part_selection: None,
            selected_guides: Default::default(),
            can_undo: false,
            can_unhide_last: false,
            can_unhide_all: false,
            can_redo: false,
            #[cfg(not(target_arch = "wasm32"))]
            pending_layer_removal: None,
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
            #[cfg(not(target_arch = "wasm32"))]
            clip: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_cut: None,
            dirty: false,
            busy: false,
            error: None,
            command_notice: None,
            chinese: false,
            inspector_open: None,
            other_inspector_open: None,
            narrow_layout: false,
            panel: Panel::Structure,
            focus_outliner: false,
            search: String::new(),
            outliner_filter: Default::default(),
            tree_order: Default::default(),
            object_isolation: Default::default(),
            layer_search: String::new(),
            layer_filter: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            layer_usage: Default::default(),
            layer_rows: Default::default(),
            layer_order: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            layer_template: None,
            layer_isolation: Default::default(),
            layers: Vec::new(),
            layer_folders: Vec::new(),
            active_layer: String::new(),
            views: Vec::new(),
            scene_browser: scene_browser::SceneBrowser::default(),
            tool: Tool::Select,
            rail_tools: Tool::RAIL.to_vec(),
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
            array_seed: None,
            tools_open: false,
            command_search: String::new(),
            focus_commands: false,
            command_choice: 0,
            command_composing: false,
            command_return_focus: None,
            value_invalid: false,
            dialog: None,
            paint_material: None,
            #[cfg(not(target_arch = "wasm32"))]
            paint_sample: None,
            paint_default: false,
            paint_edges: false,
            paint_sample_armed: false,
            paint_sample_press: false,
            tape_mode: TapeMode::default(),
            tape_hover_requested: false,
            control_tap: Default::default(),
            line_inference: Default::default(),
            line_locks: Default::default(),
            alt_tap: Default::default(),
            #[cfg(not(target_arch = "wasm32"))]
            rotating_from_move: false,
            alternate_mode: false,
            part_copy_blocked: false,
            plane: Default::default(),
            scale_uniform: false,
            shift_down: false,
            pending_segment: None,
            last_drawing: None,
            circle_sides: 24,
            polygon_sides: 6,
            arc_segments: 16,
            value_text: String::new(),
            value_focus: false,
            pending_value: None,
            confirmed_value: None,
            value_point: None,
            value_eye: [0.0; 3],
            value_offset: 0.0,
            value_extrusion: 0.0,
            last_pull: None,
            last_offset: None,
            current_view: None,
            confirm: None,
        })
    }

    fn t<'a>(&self, english: &'a str, chinese: &'a str) -> &'a str {
        if self.chinese { chinese } else { english }
    }

    // Translate only a new project's placeholder. A file on disk can have
    // exactly the same name and must keep it across language changes.
    fn untitled_label(&self, name: &str, path: Option<&std::path::Path>) -> Option<&'static str> {
        (path.is_none() && matches!(name, "未命名.fm" | "Untitled.fm"))
            .then(|| self.t("Untitled.fm", "未命名.fm"))
    }

    fn document_label(&self) -> &str {
        self.untitled_label(&self.document_name, self.document_path.as_deref())
            .unwrap_or(&self.document_name)
    }

    fn begin(&mut self) {
        self.command_notice = None;
        // A newer operation owns the busy state and any follow-up action.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.layer_template = None;
        }
        self.interrupt_save();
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
                match command["op"].as_str() {
                    Some("style_apply" | "style_mix") => {
                        match self.native_style_request(&command) {
                            Ok(Some(request)) => self.submit_native(ctx, request, update),
                            Ok(None) => {}
                            Err(error) => self.error = Some(error),
                        }
                        return;
                    }
                    Some("watermark_delete") => {
                        self.confirm_watermark_removal(&command);
                        return;
                    }
                    Some("watermark_move" | "watermark_update" | "watermark_display") => {
                        self.edit_native_watermark(ctx, &command, update);
                        return;
                    }
                    Some("appearance_set") => {
                        self.edit_native_style(ctx, &command);
                        return;
                    }
                    Some("modeling_aids") => {
                        if let Some(changes) = command["aids"].as_object() {
                            let mut aids = json!(self.viewport.modeling_aids());
                            if changes.contains_key("selected") {
                                aids["selected_explicit"] = json!(true);
                            }
                            for (key, value) in changes {
                                aids[key] = value.clone();
                            }
                            command["aids"] = aids;
                        }
                    }
                    Some("scene_add" | "scene_update" | "scene_show") => {
                        command["pane"] = json!(self.viewport.slot());
                        if command["op"] != "scene_show" {
                            command["style"] = json!(self.native_style());
                        }
                    }
                    _ => {}
                }
                match crate::native::command(&command, &self.objects) {
                    Ok(mut request) => {
                        use crate::native::RetainedRows;
                        let retained = match command["op"].as_str() {
                            Some("component_unique") if !self.edit_path.is_empty() => {
                                use formo_api::{Step, Target};
                                let Some(targets) = self.member_unique_targets() else { return };
                                if request.steps.len() != targets.len()
                                    || !request.steps.iter().zip(targets).all(|(step, expected)| {
                                        matches!(step, Step::MakeUnique { target: Target::Id { id } }
                                            if id.as_str() == expected)
                                    })
                                {
                                    return;
                                }
                                // The commands follow model order. Keep the full selection
                                // separately in pick order, including unchanged companions.
                                (self.selected.len() > 1).then(|| {
                                    let (whole, parts) = self.part_selection.as_ref().map_or_else(
                                        || (self.selected.clone(), Default::default()),
                                        |p| p.split_owners(),
                                    );
                                    RetainedRows::UniqueMember {
                                        path: self.python_console.edit_ids.clone(),
                                        geometry: formo_core::model::CopiedSelection { whole, parts },
                                    }
                                })
                            }
                            Some("component_unique") if self.geometry_with_project_rows() => {
                                if !self.can_retain_project_rows() || !self.hidden_selection.is_empty() {
                                    return;
                                }
                                let (whole, parts) = match &self.part_selection {
                                    Some(p) if p.matches(&self.selected) => p.split_owners(),
                                    Some(_) => return,
                                    None => (self.selected.clone(), Default::default()),
                                };
                                Some(RetainedRows::Unique {
                                    geometry: formo_core::model::CopiedSelection { whole, parts },
                                    rows: self.selected_project_rows(),
                                })
                            }
                            Some("object_lock") if command.get("ids").is_some() && self.needs_lock_rows() => {
                                use formo_api::{EditTargets, ObjectEdit, Step, Target};
                                let Some(ids) = self.mixed_lock_targets() else { return };
                                let [Step::EditObjects {
                                    targets: EditTargets::Items(targets),
                                    edit: ObjectEdit::SetLocked { locked: true },
                                }] = request.steps.as_slice() else { return };
                                let Some(pick) = &self.part_selection else { return };
                                let (whole, parts) = pick.split_owners();
                                if parts.is_empty() || parts.len() + whole.len() != self.selected.len()
                                    || !whole.iter().map(String::as_str).eq(ids)
                                    || targets.len() != whole.len()
                                    || !targets.iter().zip(&whole).all(|(t, expected)| {
                                        matches!(t, Target::Id { id } if id == expected)
                                    })
                                {
                                    return;
                                }
                                Some(RetainedRows::Lock {
                                    path: self.python_console.edit_ids.clone(),
                                    geometry: formo_core::model::CopiedSelection { whole, parts },
                                    hits: pick.parts().map(|p| {
                                        (p.id.clone(), (!p.closed()).then_some(p.grip.anchor))
                                    }).collect(),
                                })
                            }
                            Some("explode") if request.steps.len() > 1 || self.needs_ungroup_rows() => {
                                // Only the wrappers become steps, in pick order. Never
                                // accept a shorter request or drop a companion on failure.
                                let Some(ids) = self.ungroup_targets() else { return };
                                if request.steps.len() != ids.len()
                                    || !request.steps.iter().zip(&ids).all(|(step, &target)| {
                                        matches!(step, formo_api::Step::Ungroup { id } if id.as_str() == target)
                                    })
                                {
                                    return;
                                }
                                if ids.len() == self.selected.len() {
                                    None
                                } else {
                                    let Some(rows) = self.mixed_ungroup_rows(&ids) else {
                                        self.command_notice = Some((ctx.input(|i| i.time) + 3.0, self.t(
                                            "Could not verify all selected edges and faces. Check visibility and protection, then reselect.",
                                            "无法核实全部伴选边面。请检查显隐和保护状态后重新选择。",
                                        ).into()));
                                        return;
                                    };
                                    Some(rows)
                                }
                            }
                            Some("make_group") if command.get("parts").is_some() => {
                                let Some(pick) = self.part_selection.as_deref() else { return };
                                if !pick.partial() || !pick.matches(&self.selected)
                                    || self.edit_path.len() != self.python_console.edit_ids.len()
                                {
                                    return;
                                }
                                let rows = if self.geometry_with_project_rows() {
                                    if !self.can_retain_project_rows() {
                                        return;
                                    }
                                    Some(self.selected_project_rows())
                                } else {
                                    None
                                };
                                // The command groups whole owners separately and sorts
                                // partial rows by UID. Preserve the original pick for M.
                                Some(RetainedRows::GroupParts {
                                    path: self.python_console.edit_ids.clone(),
                                    rows,
                                    hits: pick.parts().map(|p| {
                                        (p.id.clone(), (!p.closed()).then_some(p.grip.anchor))
                                    }).collect(),
                                })
                            }
                            Some("make_group" | "component_make" | "explode") if self.geometry_with_project_rows() => {
                                if !self.can_retain_project_rows() {
                                    return;
                                }
                                Some(RetainedRows::Regroup(self.selected_project_rows()))
                            }
                            Some("rotate" | "rotate_guide") if self.has_selected_annotations()
                                && command["copy"] == false =>
                            {
                                Some(RetainedRows::Rotation {
                                    dimensions: self.annotations.selected_dimensions.clone(),
                                    labels: self.annotations.selected_labels.clone(),
                                })
                            }
                            // Paste and array revisions have their own frozen sources.
                            // Only the first placement can restore the original annotation picks.
                            Some("move" | "move_guide" | "rotate" | "rotate_guide") if self.has_selected_annotations()
                                && command["copy"] == true
                                && command.get("first_copy_revision").is_none()
                                && matches!(&self.pending_gesture,
                                    Some(Gesture::CopyCommitted(seed)) if !seed.pasted && seed.frozen.is_none()) =>
                            {
                                Some(RetainedRows::Copy {
                                    dimensions: self.annotations.selected_dimensions.clone(),
                                    labels: self.annotations.selected_labels.clone(),
                                })
                            }
                            _ => None,
                        };
                        if command["op"] == "component_unique" {
                            self.name_unique_components(&mut request);
                        }
                        self.submit_native_edit(ctx, request, update, retained);
                    }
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
    fn submit_native(&mut self, ctx: &Context, request: formo_api::Request, update: Update) {
        self.submit_native_edit(ctx, request, update, None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn submit_native_edit(
        &mut self,
        ctx: &Context,
        mut request: formo_api::Request,
        update: Update,
        retained: Option<crate::native::RetainedRows>,
    ) {
        if self.busy || !self.is_native() {
            return;
        }
        if let (Some(session), Some(revision)) = (self.session.clone(), self.modeling.revision()) {
            if request.base.is_none() {
                request.base = Some(revision.to_owned());
            }
            let job = if let Some(rows) = retained {
                crate::native::Job::EditWithRetainedRows { session, request, rows }
            } else if self.edit_path.is_empty() {
                crate::native::Job::Command { session, request }
            } else {
                crate::native::Job::ScopedCommand {
                    session,
                    path: self.python_console.edit_ids.clone(),
                    request,
                }
            };
            self.native_snapshot(ctx, job, update);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn copy_direction(&self, command: &Value) -> Option<CopyDirection> {
        if let Some(seed) = &self.array_seed {
            return seed.direction;
        }
        if let Some(angle) = command["angle_deg"].as_f64() {
            return (angle != 0.).then_some(CopyDirection::Angular(angle.signum()));
        }
        let delta = serde_json::from_value::<[f64; 3]>(command["delta"].clone()).ok()?;
        glam::DVec3::from(delta)
            .try_normalize()
            .map(CopyDirection::Linear)
    }

    fn copy_seed(&self, command: Value) -> ArraySeed {
        #[cfg(not(target_arch = "wasm32"))]
        let originals = self
            .array_seed
            .as_ref()
            .map(|s| s.originals.clone())
            .unwrap_or_else(|| {
                let ids = command["ids"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_else(|| std::slice::from_ref(&command["id"]));
                std::sync::Arc::new(
                    ids.iter()
                        .filter_map(|v| {
                            let id = v.as_str()?;
                            Some((id.to_owned(), self.viewport.copy_source(id)?))
                        })
                        .collect(),
                )
            });
        ArraySeed {
            #[cfg(not(target_arch = "wasm32"))]
            direction: self.copy_direction(&command),
            #[cfg(not(target_arch = "wasm32"))]
            move_base: self.move_origin(),
            #[cfg(not(target_arch = "wasm32"))]
            copies: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            guide_copies: 0..0,
            command,
            #[cfg(not(target_arch = "wasm32"))]
            rebuild: false,
            #[cfg(not(target_arch = "wasm32"))]
            pasted: false,
            #[cfg(not(target_arch = "wasm32"))]
            frozen: None,
            #[cfg(not(target_arch = "wasm32"))]
            originals,
        }
    }

    fn edit(&mut self, ctx: &Context, command: Value) {
        let op = command["op"].as_str();
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && op == Some("object_layer")
            && (self.local_layer_selection() || !self.reference_image.selected.is_empty()
                || self.annotations.selected_plane.is_some())
        {
            // All layer controls share this route. A loose edge or face must
            // never reach the whole-object command, even if its pick expired.
            let (Some(layer), Some(session), Some(base)) = (
                command["layer"].as_str(), &self.session, self.modeling.revision(),
            ) else {
                return;
            };
            if !self.enabled(Action::AssignLayer, ctx)
                || command["ids"] != json!(self.selected)
            {
                return;
            }
            use crate::native::LayerSelection;
            let selection = if let Some(id) = self.annotations.selected_plane {
                LayerSelection::Plane(id)
            } else if self.reference_image.selected.is_empty() {
                let (whole, parts) = self.part_selection.as_deref().map_or_else(
                    || (self.selected.clone(), Default::default()),
                    |pick| pick.split_owners(),
                );
                LayerSelection::Entities {
                    geometry: formo_core::model::CopiedSelection { whole, parts },
                    rows: self.selected_project_rows(),
                }
            } else {
                LayerSelection::Pictures(
                    self.reference_selection().iter().map(|p| p.material.clone()).collect(),
                )
            };
            self.native_snapshot(
                ctx,
                crate::native::Job::AssignSelectionLayer {
                    session: session.clone(),
                    base: base.to_owned(),
                    path: self.python_console.edit_ids.clone(),
                    selection,
                    layer: layer.to_owned(),
                    create: command["create"] == true,
                    chinese: self.chinese,
                },
                Update::Edited { select_result: false, line: false },
            );
            return;
        }
        if matches!(op, Some("group_reparent" | "undo" | "redo")) {
            self.command(ctx, command, Update::OutlinerHistory);
            return;
        }
        let select_result = matches!(
            op,
            Some(
                "line"
                    | "rectangle"
                    | "rotated_rectangle"
                    | "inset_rectangle"
                    | "inset_circle"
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
            || (op == Some("move") || self.is_native() && matches!(op,Some("rotate"|"flip")))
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

    fn interrupt_save(&mut self) {
        if self.saving_document.take().is_some() {
            self.after_save = None;
            #[cfg(any(target_arch = "wasm32", test))]
            {
                self.pending_download = None;
                self.picked_web_model = None;
            }
        }
    }

    fn save(&mut self, ctx: &Context, mode: api::SaveMode) {
        #[cfg(not(target_arch = "wasm32"))]
        api::use_document_directory(self.document_path.as_deref());
        // Native FM writes the entire document at the checked revision.
        // Scope is session-only and saving must not interrupt the active tool.
        if !self.is_native() && !self.edit_path.is_empty() {
            self.command(
                ctx,
                json!({"op":"leave_all_groups"}),
                Update::Context(api::AfterScope::Save(mode)),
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
        self.sync_view_geometry(false);
        self.modeling
            .applied(Some(ack.revision), Some(ack.document_id));
        self.can_undo = ack.can_undo;
        self.can_redo = ack.can_redo;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pending_layer_removal = None;
        }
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
                    #[cfg(not(target_arch = "wasm32"))]
                    let cut = self.pending_cut.take().filter(|(id, _)| *id == sequence);
                    let submitted=self.pending_value.take().filter(|(seq,_,_)|*seq==sequence);
                    let repeat = self.pending_repeatable.take();
                    let history = self.document_edits.current.history;
                    if result.is_err() {
                        self.layer_isolation.pending = None;
                        self.object_isolation.pending = None;
                        let retry = matches!(self.pending_gesture, Some(Gesture::CopyCommitted(_)));
                        #[cfg(not(target_arch = "wasm32"))]
                        let retry = retry
                            || (matches!(self.pending_gesture, Some(Gesture::ProfileCommitted(
                                DrawnProfile::Motion { .. }, _
                            ))) && self.last_motion().is_some());
                        if !retry {
                            self.cancel_transform();
                        }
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
                            let changed=matches!(update,Update::Edited{..})
                                && !self.selected_while_busy
                                && self.modeling.revision()!=snapshot.revision.as_deref()
                                && self.session.as_ref()==Some(&snapshot.session);
                            let input_tool=self.tool;
                            if changed && repeat == Some(Action::MakeGroup) && self.geometry_with_project_rows() {
                                let notice = if self.has_selected_annotations() {
                                    self.t(
                                        "Geometry grouped. Annotations and guides stayed in place.",
                                        "几何体已建组，标注和辅助对象留在原位。",
                                    )
                                } else {
                                    self.t("Geometry grouped. Guides stayed in place.", "几何体已建组，辅助对象留在原位。")
                                };
                                self.command_notice = Some((ctx.input(|i| i.time) + 3.0, notice.into()));
                                ctx.request_repaint_after(std::time::Duration::from_secs(3));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            let counts = snapshot.instance_counts.filter(|_| !self.selected_while_busy);
                            #[cfg(not(target_arch = "wasm32"))]
                            let sign = if matches!(update, Update::Context(api::AfterScope::EditSign))
                                && !self.selected_while_busy
                                && self.session.as_ref() == Some(&snapshot.session)
                                && self.modeling.revision() == snapshot.revision.as_deref()
                            {
                                self.solid_text_target()
                            } else {
                                None
                            };
                            #[cfg(not(target_arch = "wasm32"))]
                            let template = snapshot.layer_template_import.filter(|_| {
                                self.session.as_ref() == Some(&snapshot.session)
                                    && self.modeling.same_document(&snapshot.document_id)
                            }).map(|counts| {
                                (counts, self.drafting.brick_library_changed(&snapshot.drafting))
                            });
                            // A successful replacement clears both searches. Release
                            // only those fields before handling the next viewport key.
                            if matches!(update, Update::Demo | Update::Replaced | Update::Opened)
                                || matches!(update, Update::Resynced)
                                    && self.modeling.document_id() != snapshot.document_id.as_deref()
                            {
                                self.release_search_focus(ctx);
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            let scale_figure_fallback = snapshot.scale_figure_fallback;
                            self.apply_snapshot(snapshot, update, render);
                            #[cfg(not(target_arch = "wasm32"))]
                            if scale_figure_fallback {
                                let notice = self.t(
                                    "Custom figure unavailable. Using Engineer for this document. Check the image and height in Preferences.",
                                    "自定义人物不可用，本次新建改用工程师。请在偏好设置中检查图片和高度。",
                                );
                                self.command_notice = Some((ctx.input(|i| i.time) + 8., notice.into()));
                                ctx.request_repaint_after(std::time::Duration::from_secs(8));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            if let Some(((added, updated), bricks_changed)) = template {
                                self.layer_template_imported(ctx, added, updated, bricks_changed);
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            if let Some(id) = sign
                                && self.edit_path.is_empty()
                                && self.outliner_groups.iter().any(|g| g.id == id && g.solid_text)
                            {
                                self.select([id.clone()], egui::Modifiers::NONE);
                                self.open_solid_text(ctx, Some(id));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            if let Some((elsewhere, skipped)) = counts {
                                self.show_instance_counts(ctx, elsewhere, skipped);
                            }
                            if changed && self.tool==input_tool && let Some((_,label,text))=submitted {
                                // Zero means automatic grid spacing or an unrestricted rim.
                                #[cfg(not(target_arch = "wasm32"))]
                                let (label, text) = if matches!(self.recent_terrain_build(), Some((_, _, 0.))) {
                                    self.sculpt_value().unwrap_or((label, text))
                                } else {
                                    (label, text)
                                };
                                self.confirmed_value = Some((label, text));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            if let Some((_, clip)) = cut
                                && matches!(update, Update::Edited { .. })
                                && self.session.as_ref() == Some(&clip.session)
                                && self.modeling.revision().is_some_and(|r| r != clip.revision)
                            {
                                self.clip = Some(*clip);
                            }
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
                            if let Update::Context(api::AfterScope::Save(mode)) = update {
                                self.save(ctx, mode);
                            }
                        }
                        Err(error) => {
                            self.pending_segment = None;
                            self.pending_gesture = None;
                            self.pending_open_path = None;
                            self.after_save = None;
                            #[cfg(any(target_arch = "wasm32", test))]
                            { self.picked_web_model = None; }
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
                #[cfg(any(target_arch = "wasm32", test))]
                Event::DownloadRequested(sequence, name) => {
                    if self.saving_document.is_some() && self.modeling.accepts(sequence) {
                        self.pending_download = Some((sequence, name));
                    }
                }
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
                        self.interrupt_save();
                        self.error = Some(error);
                        #[cfg(not(target_arch = "wasm32"))]
                        self.local_mcp_saved(ctx, false);
                    }
                },
                Event::Saved(_, result, _stamp) => {
                    self.busy = false;
                    #[cfg(any(target_arch = "wasm32", test))]
                    if !matches!(result, Ok(Some(_))) {
                        self.picked_web_model = None;
                    }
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
        if native_edit {self.solid_text.close();}
        #[cfg(not(target_arch = "wasm32"))]
        if native_edit || self.session.as_ref() != Some(&snapshot.session) {
            self.layer_usage = Default::default();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let same_selection = accept_selection && self.session.as_ref() == Some(&snapshot.session);
        #[cfg(not(target_arch = "wasm32"))]
        let prior_hits = if same_selection && snapshot.unique_selection {
            self.part_selection.as_ref().filter(|p| p.partial() && p.matches(&self.selected)).cloned()
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let keep_picture_pick = snapshot.layer_controls_only && same_selection
            && snapshot.edit_path.is_empty()
            && !self.reference_selection().is_empty();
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
        if self.is_native() && (replaced || self.session.as_ref() != Some(&snapshot.session)) {
            self.last_repeatable = None;
            self.pending_repeatable = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let prior_array = if native_edit { self.array_seed.take() } else { None };
        if replaced
            || native_edit
            || matches!(
                update,
                Update::Selection | Update::Resynced | Update::OutlinerHistory
            )
        {
            self.array_seed = None;
            self.last_drawing = None;
            self.confirmed_value = None;
            if self.part_copy_blocked {
                self.clear_single_use_mode();
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut independent_paste = false;
        #[cfg(not(target_arch = "wasm32"))]
        let mut welded_copy = false;
        if let Some(Gesture::CopyCommitted(array)) = &mut self.pending_gesture {
            let seed = &mut array.command;
            if seed.get("first_copy_revision").is_none() {
                seed["first_copy_revision"] = json!(self.modeling.revision());
            }
            let added = seed["array"].as_i64().map_or(1, |n| {
                let previous = if seed["include_first"] == true {
                    0
                } else {
                    seed["array_from"].as_i64().unwrap_or(1).unsigned_abs()
                };
                n.unsigned_abs().saturating_sub(previous) as usize
            });
            let count = added
                * seed
                    .get("ids")
                    .and_then(Value::as_array)
                    .map_or(1, Vec::len);
            let independent = matches!(seed["op"].as_str(), Some("move_guide" | "rotate_guide"))
                || snapshot.selection.len() == count
                    && snapshot
                        .selection
                        .iter()
                        .all(|id| self.objects.iter().all(|o| o.id != *id));
            #[cfg(not(target_arch = "wasm32"))]
            {
                if native_edit && accept_selection && !replaced {
                    let previous = prior_array.filter(|_| {
                        seed["array"].is_number() && seed["include_first"] != true
                    });
                    array.guide_copies = snapshot.added_guides;
                    if let Some(prev) = &previous
                        && !array.guide_copies.is_empty()
                        && prev.guide_copies.end == array.guide_copies.start
                    {
                        array.guide_copies.start = prev.guide_copies.start;
                    }
                    if independent && !snapshot.selection.is_empty() {
                        if let Some(prev) = previous {
                            array.copies = prev.copies;
                        }
                        array.copies.extend_from_slice(&snapshot.selection);
                    }
                }
                // Subsequent array extensions no longer have the original
                // local selection. Do not select a stationary weld owner.
                welded_copy = !independent;
                independent_paste = array.pasted
                    && independent
                    && accept_selection
                    && matches!(update, Update::Edited { .. });
            }
            #[cfg(not(target_arch = "wasm32"))]
            let preserved = array.frozen.is_some() || !independent
                && (|| {
                    let ids = seed.get("ids").and_then(Value::as_array).map_or_else(
                        || Some(vec![seed["id"].as_str()?]),
                        |ids| ids.iter().map(Value::as_str).collect::<Option<Vec<_>>>(),
                    )?;
                    // Never append using changed rows. A confirmed rebuild
                    // rebinds all owners to the first copy's history entry.
                    let whole = seed.get("elements").is_none() && seed.get("parts").is_none();
                    let mut sources = std::collections::BTreeMap::new();
                    let mut placements = Vec::new();
                    for id in ids {
                        let before = self.objects.iter().find(|o| o.id == id);
                        let after = snapshot.objects.as_ref()?.iter().find(|o| o.id == id);
                        // A bridge can retire its own source, including at
                        // the root. Only the reviewed history can bind that
                        // occurrence. Never append via the surviving owner.
                        if array.originals.contains_key(id)
                            && (before.is_none() || after.is_none())
                            && (!whole && !self.edit_path.is_empty()
                                || snapshot.copied_selection.is_some())
                        {
                            array.rebuild = true;
                            continue;
                        }
                        let (before, after) = (before?, after?);
                        if before.layer != after.layer || before.material != after.material {
                            if snapshot.copied_selection.is_some() && array.originals.contains_key(id) {
                                array.rebuild = true;
                                continue;
                            }
                            return None;
                        }
                        // A closed placement has no topology rows. A weld
                        // elsewhere in this same copy must not lose its ID.
                        if before.placement.is_none()
                            && after.placement.is_none()
                            && before.bounds == after.bounds
                            && after.editable && !after.hidden && !after.locked
                            && (whole || seed["placements"].as_array()
                                .is_some_and(|p| p.iter().any(|v| v == id)))
                        {
                            placements.push(id.to_owned());
                            continue;
                        }
                        let original = array.originals.get(id)?;
                        let scene = snapshot.mesh.as_ref()?;
                        if let Some(rows) = Viewport::preserved_copy_rows(original, scene, id) {
                            if whole {
                                sources.insert(id.to_owned(), rows);
                            }
                        } else if after.editable && !after.hidden && !after.locked {
                            array.rebuild = true;
                        } else {
                            return None;
                        }
                    }
                    if whole && !array.rebuild && !sources.is_empty() {
                        if !placements.is_empty() {
                            seed["placements"] = json!(placements);
                        }
                        seed["whole_before_weld"] = json!(true);
                        seed["parts"] = json!(sources);
                    }
                    Some(())
                })()
                .is_some();
            #[cfg(target_arch = "wasm32")]
            let preserved = false;
            if !native_edit || replaced || !accept_selection || !(independent || preserved) {
                self.pending_gesture = Some(Gesture::Idle);
            }
        }
        if replaced {
            self.last_pull = None;
            self.last_offset = None;
            // Keep the prewarmed renderer when the first document arrives.
            self.interrupt_save();
            self.reference_image = Default::default();
            self.solid_text.close();
            self.reset_view_grid(render.filter(|_| self.session.is_some()));
            #[cfg(not(target_arch = "wasm32"))]
            { self.construction = None; }
            self.document_name = snapshot.name;
            self.document_path = self.pending_open_path.take();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if replaced || new_document || self.session.as_ref() != Some(&snapshot.session) {
            self.reset_assistant(Some(&snapshot.session));
            self.solid_inspector = Default::default();
            self.solid_tools.close();
        }
        self.session = Some(snapshot.session);
        self.can_undo = snapshot.can_undo;
        self.can_unhide_last = snapshot.can_unhide_last;
        self.can_unhide_all = snapshot.can_unhide_all;
        self.can_redo = snapshot.can_redo;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pending_layer_removal = snapshot.pending_layer_removal;
        }
        self.can_group = snapshot.can_group;
        self.solid_tools.available = snapshot.solid_tools_available;
        self.can_paste = snapshot.can_paste;
        #[cfg(not(target_arch = "wasm32"))]
        let old_sun_site = (self.site.latlon(), self.north.degrees);
        self.north.degrees = snapshot.north_deg;
        let previous_history = self.document_edits.current.history;
        self.apply_history_state(snapshot.history_state, replaced);
        if matches!(update, Update::Clipboard) {
            return;
        }
        self.load_units(snapshot.units);
        if snapshot.mesh.is_some() {
            self.invalidate_components(replaced);
        }
        let keep_row = !replaced && matches!(update, Update::Edited { select_result: false, .. });
        // Filing a layer and replaying that edit never renumber note rows.
        // Visibility and lock changes must still invalidate unavailable picks.
        #[cfg(not(target_arch = "wasm32"))]
        let filing = snapshot.preserves_parts && snapshot.layer_controls_only
            && !new_document && !replaced && same_selection
            && (keep_row || matches!(update, Update::OutlinerHistory));
        #[cfg(not(target_arch = "wasm32"))]
        let unchanged_notes = (self.is_native() && self.has_selected_annotations()
            && (filing || (keep_row && snapshot.preserves_parts && !native_edit && !new_document)))
            .then(|| (
                std::mem::take(&mut self.annotations.selected_dimensions),
                std::mem::take(&mut self.annotations.selected_labels),
            ));
        #[cfg(not(target_arch = "wasm32"))]
        let keep_row = keep_row || filing;
        #[cfg(target_arch = "wasm32")]
        let filing = false;
        let cuts_changed = self.annotations.apply(snapshot.annotations, self.is_native(), keep_row, filing);
        self.load_sheets(snapshot.sheets, replaced);
        #[cfg(not(target_arch = "wasm32"))]
        {
            // A completed Set height gesture already dropped all references.
            let ready_for_height = matches!(update, Update::Edited { .. })
                && matches!(self.terrain_viewport_tool(), Some(crate::viewport::ViewportTool::TerrainHeight));
            if replaced || native_edit && !ready_for_height {
                self.cancel_terrain_placement();
            }
            self.terrain.apply(snapshot.terrain, replaced);
            self.site.apply(snapshot.site, replaced);
            if self.is_native()
                && !replaced
                && old_sun_site != (self.site.latlon(), self.north.degrees)
            {
                self.refresh_shadow_site();
            }
            self.invalidate_bim();
            self.blender.refresh_lights(replaced);
        }
        if replaced {
            self.reset_materials();
        }
        self.reset_animation_media();
        // Only a service scene recall needs to detect changes outside native history.
        let service_scene = matches!(update, Update::SceneShown) && !self.is_native();
        let visibility_changed = service_scene && {
            let before: std::collections::HashSet<_> =
                self.layers.iter().map(|l| (&l.name, l.visible)).collect();
            snapshot
                .layers
                .iter()
                .any(|l| before.contains(&(&l.name, !l.visible)))
        };
        // Native rename keeps the layer's slot. Track it through undo and redo
        // without rebinding rows during project switches or layer additions.
        if native_edit && !replaced && self.layers.len() == snapshot.layers.len() {
            let mut changed = self.layers.iter_mut().zip(&snapshot.layers)
                .filter(|(old, new)| old.name != new.name);
            if let Some((old, new)) = changed.next() && changed.next().is_none() {
                self.layer_rows.rename(&old.name, &new.name);
                old.name.clone_from(&new.name);
            }
        }
        self.layer_isolation.refresh(
            &self.layers,
            &snapshot.layers,
            previous_history,
            snapshot.history_state,
            update,
            replaced,
        );
        if !replaced {
            self.layer_rows.refresh_folders(&self.layer_folders, &snapshot.layer_folders);
        }
        self.layer_folders = snapshot.layer_folders;
        self.layers = snapshot.layers;
        self.layer_order.invalidate();
        self.tree_order.invalidate();
        self.drafting.apply(snapshot.drafting, snapshot.drafting_import, replaced);
        self.layer_rows.retain(&self.layers);
        self.active_layer = snapshot.active_layer;
        self.views = snapshot.views;
        self.scene_browser.update(snapshot.scene_folders, replaced);
        if self.is_native() && !replaced {
            self.refresh_scene_focus(snapshot.pane_views, matches!(update, Update::SceneShown));
        } else {
            self.load_view_scenes(snapshot.current_view, snapshot.pane_views);
        }
        if replaced {
            self.tree_order = Default::default();
        }
        if let Some(groups) = snapshot.outliner_groups {
            if self.is_native() {
                self.tree_order.sync_branches(&groups);
                if let Some(mut id) = snapshot.reveal_moved.as_deref() {
                    for row in groups.iter().rev() {
                        if row.id == id {
                            if let Some(parent) = &row.parent {
                                self.tree_order.collapsed.remove(parent);
                                id = parent;
                            } else {
                                self.tree_order.folded.remove(&row.layer);
                                break;
                            }
                        }
                    }
                }
            }
            self.outliner_groups = groups;
        } else if replaced {
            self.outliner_groups.clear();
        }
        self.object_isolation.refresh(
            &self.outliner_groups, previous_history, snapshot.history_state, update, replaced,
        );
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
                #[cfg(not(target_arch = "wasm32"))]
                self.layer_owner_rows.take();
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
        self.retain_material_images();
        if native_edit && self.paint_material.as_ref().is_some_and(|brush| {
            !self.materials.iter().any(|m| m.name == *brush)
        }) {
            self.paint_material = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.paint_sample.as_ref().is_some_and(|(asset, _)| {
            !self.materials.iter().any(|m| {
                Some(&m.name) == self.paint_material.as_ref() && m.texture.as_ref() == Some(asset)
            })
        }) {
            self.paint_sample = None;
        }
        let previous_display = self.viewport.display;
        let old_aids = self.viewport.modeling_aids();
        let line = matches!(update, Update::Edited { line: true, .. });
        let refresh_appearance =
            snapshot.mesh.is_some() && snapshot.group_splices.is_none() && !snapshot.placement_only;
        if let Some(mesh) = snapshot.mesh {
            // A confirmed cut or deletion can change the bounds without
            // leaving a pending tool gesture. Keep each pane where it was.
            let keep_frame = self.is_native()
                && matches!(
                    update,
                    Update::Context(_) | Update::SceneShown | Update::GroupDisplay
                )
                || native_edit && !replaced;
            self.viewport
                .set_scene_update(mesh, snapshot.group_splices.as_deref(), keep_frame);
            self.sync_view_geometry(keep_frame);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native_edit && !replaced {
            self.refresh_reference_selection(keep_picture_pick && !new_document);
        }
        if refresh_appearance && (!self.is_native() || replaced) {
            self.load_view_appearance(snapshot.appearance, snapshot.pane_appearance, replaced);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.load_native_watermarks(snapshot.native_watermarks);
        }
        if let Some((slot, style)) = snapshot.pane_style {
            self.set_native_style(slot, style);
        }
        let appearance_changed = previous_display != self.viewport.display;
        let line_closed = !self.is_native() && line && snapshot.selected.is_some();
        if self.is_native()
            && let Some(Gesture::Line { points, owner, .. }) = &mut self.pending_gesture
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
        let changed_context = snapshot.instance_counts.is_some() || self.edit_path != snapshot.edit_path
            || matches!(update, Update::Context(_) | Update::OutlinerPicked);
        #[cfg(not(target_arch = "wasm32"))]
        if self.python_console.edit_ids != snapshot.edit_ids {
            self.solid_inspector = Default::default();
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.plugin_snapshot(snapshot.edit_ids, replaced);
        if self.is_native()
            && (replaced
                || changed_context
                || native_edit && !matches!(self.pending_gesture, Some(Gesture::ScaleCommitted)))
        {
            // An inferred world pivot belongs to the revision that supplied it.
            self.precise_scale = None;
        }
        if changed_context || native_edit {
            self.group_click = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if replaced || changed_context || native_edit {
            // Only a successful independent stamp leaves all sources intact.
            if independent_paste
                && matches!(&self.pending_gesture, Some(Gesture::CopyCommitted(a)) if a.frozen.is_none())
                && !changed_context
                && !replaced
                && let Some(clip) = self.clip.as_mut()
                && let Some(revision) = self.modeling.revision()
            {
                clip.revision = revision.to_owned();
            } else if self.clip.as_ref().is_some_and(|c| {
                c.frozen.as_ref().is_none_or(|g| {
                    replaced
                        && (!(g.independent() || g.component_selection())
                            || !self.projects.inactive_session(&c.session))
                })
            }) {
                self.clip = None;
            }
            if self.is_native() {
                self.paste_pending = false;
            }
        }
        self.edit_path = snapshot.edit_path;
        self.edit_instances = snapshot.edit_instances;
        // A local edit invalidates its indices. Do not promote a selected
        // vertex, edge or face to an object selection in the new revision.
        // Display, layer activation and layer rename preserve occurrence indices.
        // A changed clipping volume may remove the exact face under the cursor.
        let aids = self.viewport.modeling_aids();
        let preserves_parts = snapshot.preserves_parts;
        // A build and its immediate corrections write only the new terrain group.
        // Source wires and guide rows keep their original indices.
        #[cfg(not(target_arch = "wasm32"))]
        let preserves_parts = preserves_parts || (
            native_edit && self.edit_path.is_empty()
            && matches!(update, Update::Edited { select_result: false, .. })
            && matches!(self.pending_gesture,
                Some(Gesture::ProfileCommitted(DrawnProfile::Terrain { .. }, _)))
        );
        let retain_parts = preserves_parts
            && !replaced
            && !changed_context
            && old_aids.show_section_cuts == aids.show_section_cuts;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some((dimensions, labels)) = unchanged_notes
            && retain_parts && !cuts_changed
        {
            self.annotations.selected_dimensions = dimensions;
            self.annotations.selected_labels = labels;
            if !self.annotations.selected_rows_editable() {
                self.annotations.selected_dimensions.clear();
                self.annotations.selected_labels.clear();
            }
        }
        let moved_part = native_edit
            && !retain_parts
            && (self.local_selection() || snapshot.hid_elements)
            && !(matches!(
                update,
                Update::Edited {
                    select_result: true,
                    ..
                }
            ) && snapshot
                .selection
                .iter()
                .any(|id| !self.selected.contains(id)));
        if (native_edit || matches!(update, Update::OutlinerHistory)) && !retain_parts
            || replaced
            || changed_context
            || matches!(update, Update::Selection | Update::Resynced)
        {
            self.part_selection = None;
            self.selected_guides.clear();
        } else if preserves_parts && !aids.show_guides {
            self.selected_guides.clear();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if replaced || changed_context {
            self.outliner_row = None;
            self.outliner_anchor = None;
        }
        if changed_context {
            if !self.edit_path.is_empty() {
                self.tree_order.reveal_scope(&self.outliner_groups, &self.objects);
            }
            self.array_seed = None;
            self.selected.clear();
            self.hidden_selection.clear();
            self.focused_object = None;
            self.set_tool(Tool::Select);
        } else {
            let select_result = accept_selection
                && matches!(update, Update::Edited { select_result: true, .. });
            let retained = self.selected.len() + self.hidden_selection.len();
            let result_ids = &snapshot.selection;
            #[cfg(not(target_arch = "wasm32"))]
            let result_ids = match &self.pending_gesture {
                Some(Gesture::CopyCommitted(seed)) if !seed.copies.is_empty() => &seed.copies,
                _ => result_ids,
            };
            let checks = retained + if select_result { result_ids.len() } else { 0 };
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
            #[cfg(not(target_arch = "wasm32"))]
            let moved_part = moved_part || welded_copy
                || matches!(&self.pending_gesture,
                Some(Gesture::CopyCommitted(seed)) if seed.rebuild || seed.pasted && !independent_paste);
            if moved_part {
                self.selected.clear();
                // Hidden IDs can become whole-object selections on reveal.
                // Never carry an expired subelement through that route.
                self.hidden_selection.clear();
            } else if select_result {
                let selection: Vec<_> = result_ids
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
                if service_scene
                    && !self.viewport.locked
                    && let Some(pose) = self
                        .views
                        .iter()
                        .find(|view| Some(&view.id) == self.current_view.as_ref())
                        .and_then(|view| view.camera)
                {
                    self.viewport.apply_pose(&pose);
                }
                if service_scene
                    && (visibility_changed
                        || cuts_changed
                        || appearance_changed
                        || snapshot.hidden_objects_changed)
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
                if accept_selection && snapshot.instance_counts.is_some() {
                    self.begin_selection_change();
                }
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
            | Update::Context(_)
            | Update::GroupDisplay
            | Update::Clipboard => {}
        }
        // Only an edit submitted by the gesture can advance its anchors.
        // Undoing an intervening material edit must not pop a line segment.
        if native_edit && !replaced && self.pending_gesture.is_none()
            && !matches!(self.gesture, Gesture::Idle)
        {
            self.set_tool(if self.gesture.linked() { Tool::Select } else { self.tool });
        }
        let changed_axes = native_edit
            && matches!(self.gesture, Gesture::ChangeAxes { .. })
            && self.pending_gesture.is_some();
        let segment = self.pending_segment.take();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(Gesture::ProfileCommitted(DrawnProfile::Motion { linked, .. }, _)) =
            &self.pending_gesture
            && (!snapshot.can_revise_motion || !accept_selection || !native_edit || changed_context)
        {
            self.pending_gesture = Some(if *linked {
                Gesture::PickLinked
            } else {
                Gesture::Idle
            });
        }
        self.finish_gesture(line_closed);
        #[cfg(not(target_arch = "wasm32"))]
        if !changed_context && !replaced && accept_selection
            && let Some(id) = snapshot.section_layer_pick
        {
            self.select_section_plane(id);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native_edit && !changed_context && !replaced && accept_selection {
            if let Some(materials) = snapshot.reference_layer_pick {
                self.restore_reference_layer_pick(&materials);
            } else if let Some(rows) = snapshot.history_selection {
                let event_hits = snapshot.selection_hits.filter(|_| same_selection);
                self.restore_history_selection(*rows, prior_hits.as_deref(), event_hits.as_deref());
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        if native_edit && !changed_context && !replaced && accept_selection
            && let Some(seed) = &self.array_seed
        {
            if let Some(rows) = snapshot.copied_selection
                && let Some(parts) = self.viewport.copied_parts(rows)
            {
                self.selected = parts.ids();
                self.hidden_selection.clear();
                self.focused_object = None;
                self.part_selection = Some(parts);
            }
            if !seed.guide_copies.is_empty() {
                self.selected_guides = self.viewport.select_guide_rows(|i| seed.guide_copies.contains(&i));
            }
        }
        if line
            && native_edit
            && !changed_context
            && !replaced
            && self.tool == Tool::Line
            && accept_selection
            && let Some(segment) = segment
            && (segment.closed || matches!(self.gesture, Gesture::Line { owner: Some(_), .. }))
        {
            self.last_drawing = self
                .modeling
                .revision()
                .map(|r| (r.to_owned(), DrawnProfile::Segment(segment)));
        }
        if changed_axes {
            self.set_tool(Tool::Select);
        }
        self.invalidate_solid_pick(native_edit || changed_context);
        if replaced {
            self.selected.clear();
            self.hidden_selection.clear();
            self.focused_object = None;
            self.search.clear();
            self.focus_outliner = false;
            self.outliner_filter = Default::default();
            self.layer_search.clear();
            self.layer_filter = Default::default();
            self.layer_rows = Default::default();
            self.paint_material = None;
            self.paint_default = false;
            self.paint_edges = false;
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.paint_sample = None;
            }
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

    #[cfg(not(target_arch = "wasm32"))]
    fn restore_history_selection(
        &mut self,
        rows: crate::api::HistorySelection,
        prior_hits: Option<&crate::viewport::PartSelection>,
        event_hits: Option<&[(String, Option<crate::viewport::PlaneAnchor>)]>,
    ) {
        // A welded member's owner can include untouched faces. Never retain
        // the fallback object selection when its exact parts are unavailable.
        self.selected.clear();
        self.hidden_selection.clear();
        self.focused_object = None;
        self.part_selection = None;
        self.selected_guides.clear();
        self.annotations.selected_dimensions.clear();
        self.annotations.selected_labels.clear();

        // Guide indices address the document, not the visible list. Keep
        // mixed selections atomic if a row is hidden, locked or clipped.
        let crate::api::HistorySelection {
            geometry: rows, mut guides, mut dimensions, mut labels,
        } = rows;
        for indices in [&mut guides, &mut dimensions, &mut labels] {
            indices.sort_unstable();
            if indices.windows(2).any(|w| w[0] == w[1]) {
                return;
            }
        }
        let picked = if guides.is_empty() {
            Default::default()
        } else {
            self.viewport.select_guide_rows(|i| guides.binary_search(&i).is_ok())
        };
        if picked.len() != guides.len()
            || self.dimension_names(&dimensions).is_none()
            || self.label_names(&labels).is_none()
        {
            return;
        }
        if rows.parts.is_empty() {
            let available = id_membership(
                self.objects.iter()
                    .filter(|o| o.editable && !o.hidden && !o.locked)
                    .map(|o| &o.id),
                rows.whole.len(),
            );
            if !rows.whole.iter().all(available) {
                return;
            }
            self.selected = rows.whole;
        } else {
            // Make Unique can reuse the current pick. Group, lock and explode
            // use hit positions bound to the original transaction.
            // Always rebuild visibility, source indices and preview outlines.
            let prior_hits = prior_hits.filter(|old| {
                let (whole, parts) = old.split_owners();
                whole == rows.whole && parts == rows.parts
            });
            let Some(mut parts) = self.viewport.regroup_parts(rows) else { return };
            if let Some(previous) = prior_hits {
                parts = parts.with_prior_hits(previous.parts()
                    .map(|p| (p.id.as_str(), (!p.closed()).then_some(p.grip.anchor))));
            } else if let Some(hits) = event_hits {
                parts = parts.with_prior_hits(hits.iter().map(|(id, hit)| (id.as_str(), *hit)));
            }
            self.selected = parts.ids();
            self.part_selection = Some(parts);
        }
        self.selected_guides = picked;
        self.annotations.selected_dimensions = dimensions;
        self.annotations.selected_labels = labels;
    }

    fn apply_outliner_selection(&mut self, ids: Vec<String>) {
        self.selected_guides.clear();
        self.part_selection = None;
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
            self.clear_part_copy_warning();
        }
    }

    fn finish_gesture(&mut self, line_closed: bool) {
        if let Some(gesture) = self.pending_gesture.take() {
            #[cfg(not(target_arch = "wasm32"))]
            if self.tool == Tool::Select && !self.selected_while_busy
                && matches!(gesture, Gesture::ReferenceUnlocked(_) | Gesture::PictureReleased(_))
            {
                let rows: Vec<_> = self.viewport.loose_images().filter(|row| !row.locked && match &gesture {
                    Gesture::ReferenceUnlocked(material) => &row.material == material,
                    Gesture::PictureReleased(previous) => !previous.contains(&row.material),
                    _ => false,
                }).cloned().collect();
                if !rows.is_empty() { self.select_references(&rows, egui::Modifiers::NONE); }
                self.gesture = Gesture::Idle;
                return;
            }
            self.clear_single_use_mode();
            self.plane = Default::default();
            self.viewport.axis_lock = None;
            self.line_locks.release_held();
            self.value_point = None;
            // A revision change invalidates the local grip. Never silently
            // turn the next vertex or edge click into a placement drag.
            self.gesture = if let Gesture::OffsetCommitted(distance) = gesture {
                self.last_offset = Some(distance);
                Gesture::Idle
            } else if let Gesture::CopyCommitted(seed) = gesture {
                self.array_seed = Some(seed);
                Gesture::Idle
            } else if let Gesture::ProfileCommitted(profile, sides) = gesture {
                let (tool, setting) = match &profile {
                    DrawnProfile::Pull(distance) => {
                        self.last_pull = Some(*distance);
                        (Tool::Extrude, None)
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    DrawnProfile::Scale(_) => (Tool::Scale, None),
                    #[cfg(not(target_arch = "wasm32"))]
                    DrawnProfile::Motion { tool, .. } => (*tool, None),
                    #[cfg(not(target_arch = "wasm32"))]
                    DrawnProfile::Terrain { .. } => (Tool::Select, None),
                    DrawnProfile::Segment(_) => (Tool::Line, None),
                    DrawnProfile::Circle(_) => (Tool::Circle, Some(&mut self.circle_sides)),
                    DrawnProfile::Polygon(_) => (Tool::Polygon, Some(&mut self.polygon_sides)),
                    #[cfg(not(target_arch = "wasm32"))]
                    DrawnProfile::Fillet { .. } => (Tool::TwoPointArc, Some(&mut self.arc_segments)),
                    DrawnProfile::TwoPointArc { .. } => {
                        (Tool::TwoPointArc, Some(&mut self.arc_segments))
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    DrawnProfile::Rectangle(_) => (Tool::Rectangle, None),
                };
                #[cfg(not(target_arch = "wasm32"))]
                let linked = matches!(profile, DrawnProfile::Motion { linked: true, .. });
                if self.tool == tool && (tool != Tool::Extrude || self.edit_instances.is_none()) {
                    if let (Some(setting), Some(n)) = (setting, sides) {
                        *setting = n;
                    }
                    self.last_drawing = self.modeling.revision().map(|r| (r.to_owned(), profile));
                }
                #[cfg(not(target_arch = "wasm32"))]
                if linked {
                    self.gesture = Gesture::PickLinked;
                    return;
                }
                Gesture::Idle
            } else if matches!(gesture, Gesture::ScaleCommitted) {
                Gesture::Idle
            } else if self.gesture.linked() && matches!(gesture, Gesture::Idle) {
                Gesture::PickLinked
            } else if line_closed { Gesture::Idle } else { gesture };
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() && self.tool == Tool::Line {
                self.bind_continued_division();
            }
        }
    }

    fn end_selection_clicks(&mut self) {
        self.group_click = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.annotations.end_selection_clicks();
            if let Some(parts) = self.part_selection.as_mut().filter(|p| p.clicks != 0) {
                std::sync::Arc::make_mut(parts).clicks = 0;
            }
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        #[cfg(not(target_arch = "wasm32"))]
        { self.rotating_from_move = false; }
        // Keep the picked parts as tool input, but end the selection click sequence.
        self.end_selection_clicks();
        self.confirmed_value = None;
        self.pending_value = None;
        self.last_drawing = None;
        self.pending_segment = None;
        #[cfg(not(target_arch = "wasm32"))]
        if !matches!(
            tool,
            Tool::Move | Tool::Rotate | Tool::Select | Tool::Orbit | Tool::Pan | Tool::Zoom | Tool::ZoomWindow
        ) {
            self.annotations.selected_labels.clear();
            self.annotations.selected_dimensions.clear();
        }
        self.array_seed = None;
        #[cfg(not(target_arch = "wasm32"))]
        self.end_plugin_tool();
        #[cfg(not(target_arch = "wasm32"))]
        self.stop_tracing();
        self.north.cancel();
        #[cfg(not(target_arch = "wasm32"))]
        let keep = if matches!(tool, Tool::Move | Tool::Select | Tool::Rotate | Tool::Scale) {
            self.reference_selection().to_vec()
        } else { Vec::new() };
        self.reference_image = Default::default();
        #[cfg(not(target_arch = "wasm32"))]
        { self.reference_image.selected = keep; }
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
        self.line_inference = Default::default();
        self.line_locks = Default::default();
        self.cancel_component_placement();
        self.cancel_solid_text_placement();
        self.cancel_annotation();
        #[cfg(not(target_arch = "wasm32"))]
        self.cancel_terrain_placement();
        if !matches!(
            tool,
            Tool::Select
                | Tool::Move
                | Tool::Rotate
                | Tool::Orbit
                | Tool::Pan
                | Tool::Zoom
                | Tool::ZoomWindow
        ) {
            self.selected_guides.clear();
        }
        self.tool = tool;
        self.paint_sample_armed = false;
        self.paint_sample_press = false;
        self.plane = Default::default();
        self.bevel.reset_targets();
        if tool == Tool::Bevel {
            self.camera_open = false;
            self.start_bevel();
        }
        self.delivery.notice = None;
        self.gesture = Gesture::default();
        self.error = None;
        self.control_tap = Default::default();
        self.alternate_mode = self.is_native() && tool == Tool::Protractor;
        self.part_copy_blocked = false;
        self.scale_uniform = false;
        self.shift_down = false;
        self.value_text.clear();
        self.value_invalid = false;
        self.value_focus = false;
        self.value_point = None;
        self.paste_pending = false;
        if tool == Tool::Move {
            self.start_selected_move();
        }
        if tool == Tool::Tape {
            self.tape_mode = TapeMode::default();
        }
        if tool == Tool::Paint {
            self.inspector_open = Some(true);
            self.panel = Panel::Structure;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_scope(&mut self, ctx: &Context, to: Vec<String>, after: api::AfterScope) {
        if self.busy {
            return;
        }
        let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) else {
            return;
        };
        let from = self.python_console.edit_ids.clone();
        self.native_snapshot(
            ctx,
            crate::native::Job::ChangeScope {
                session,
                base: base.to_owned(),
                from,
                to,
            },
            Update::Context(after),
        );
    }

    fn axes_target(&self) -> Option<(&str, Option<usize>)> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        if !self.edit_path.is_empty()
            || self.local_selection()
            || !self.hidden_selection.is_empty()
            || !self.selected_guides.is_empty()
            || !self.can_enter_native(id)
        {
            return None;
        }
        let target = self.outliner_groups.iter().find(|g| &g.id == id)?;
        if !target.component {
            return Some((id, None));
        }
        let definition = target.definition?;
        let mut count = 0;
        for peer in self
            .outliner_groups
            .iter()
            .filter(|g| g.definition == Some(definition))
        {
            if peer.parent.is_some() || peer.hidden || peer.locked {
                return None;
            }
            count += 1;
        }
        Some((id, Some(count)))
    }

    fn enter_group_target(&self) -> Option<&str> {
        if !self.is_native() {
            let [id] = self.selected.as_slice() else { return None; };
            return self.objects.iter().any(|o| o.id == *id && o.kind == "group")
                .then_some(id.as_str());
        }
        #[cfg(target_arch = "wasm32")]
        { None }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.selected_guides.is_empty() || !self.hidden_selection.is_empty()
                || self.has_selected_annotations() || self.annotations.selected_plane.is_some()
                || !self.reference_image.selected.is_empty()
            {
                return None;
            }
            let id = match self.selected.as_slice() {
                [] => return None,
                [id] => id.as_str(),
                _ => self.mixed_group_target()?,
            };
            self.can_enter_native(id).then_some(id)
        }
    }

    // Loose rows accompany the pick but never decide the new edit scope.
    // Count closed occurrences before testing whether the target can open:
    // a second locked or otherwise unavailable group is still ambiguous.
    #[cfg(not(target_arch = "wasm32"))]
    fn mixed_group_target(&self) -> Option<&str> {
        let path = &self.python_console.edit_ids;
        if self.edit_instances.is_some() || path.len() != self.edit_path.len()
            || !matches!(self.gesture, Gesture::Idle) || self.rotating_from_move
            || self.array_seed.is_some() || self.transform_preview.is_some()
            || self.part_copy_blocked || self.viewport.has_model_press() || self.paste_pending
            || self.component_placement_active() || self.plugin_tool_active()
            || self.reference_image.active() || !self.viewport.shows_model()
        {
            return None;
        }
        let pick = self.part_selection.as_deref();
        if pick.is_some_and(|p| !p.matches(&self.selected)) {
            return None;
        }
        let mut parts = pick.map(|p| p.parts());
        let mut target = None;
        for id in &self.selected {
            // The native snapshot lists only direct members as objects.
            let owner = self.layer_owner(id)?;
            if !owner.editable || owner.locked || owner.hidden {
                return None;
            }
            let part = parts.as_mut().and_then(|rows| rows.next());
            if owner.placement.is_some() {
                // A complete loose mesh can be represented by just its ID
                // after Ctrl+A. Never mistake a blocked mesh for a group.
                if let Some(p) = part {
                    if p.closed() || !p.has_geometry() || !p.vertices.is_empty()
                        || !self.editable_member_rows(p)
                    {
                        return None;
                    }
                } else if self.viewport.editable_source(std::slice::from_ref(id)).is_none() {
                    return None;
                }
            } else if target.replace(id.as_str()).is_some()
                || part.is_some_and(|p| !p.closed() || p.has_geometry() || !p.vertices.is_empty())
            {
                return None;
            }
        }
        let id = target?;
        let row = self.outliner_groups.iter().find(|row| row.id == id)?;
        (row.depth == path.len() && row.parent.as_ref() == path.last()
            && !row.solid_text && !row.protected_text && !row.billboard
            && !row.hidden && !row.locked).then_some(id)
    }

    // A shortened or stale selection must not fall back to dissolving one
    // owner and losing its companions. The single closed pick stays unchanged.
    #[cfg(not(target_arch = "wasm32"))]
    fn needs_ungroup_rows(&self) -> bool {
        self.selected.len() > 1 || self.part_selection.as_ref().is_some_and(|p| {
            !p.matches(&self.selected) || !p.closed() || p.has_geometry() || !p.vertices.is_empty()
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn mixed_geometry_only(&self) -> bool {
        (2..=formo_api::MAX_OBJECT_EDITS).contains(&self.selected.len())
            && self.hidden_selection.is_empty() && self.selected_guides.is_empty()
            && !self.has_selected_annotations() && self.annotations.selected_plane.is_none()
            && self.reference_image.selected.is_empty() && !self.preview_active()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn explicit_mixed_pick(&self) -> Option<&crate::viewport::PartSelection> {
        if !self.mixed_geometry_only() {
            return None;
        }
        let pick = self.part_selection.as_deref()?;
        let mut remaining = 131_072usize;
        for p in pick.parts() {
            // A whole mesh (including an ID-only selection) is not a loose hit.
            if p.whole && !p.closed() || !p.vertices.is_empty() {
                return None;
            }
            remaining = remaining.checked_sub(p.faces.len() + p.edges.len())?;
        }
        Some(pick)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn needs_lock_rows(&self) -> bool {
        self.part_selection.as_deref().is_some_and(|pick| {
            !pick.matches(&self.selected) || pick.parts().any(|p| {
                !p.whole || !p.vertices.is_empty() || p.closed() && p.has_geometry()
            })
        })
    }

    // A lock applies to the selected placements, never to accompanying
    // loose geometry. Validate every occurrence before splitting the pick.
    #[cfg(not(target_arch = "wasm32"))]
    fn mixed_lock_targets(&self) -> Option<Vec<&str>> {
        let path = &self.python_console.edit_ids;
        let pick = self.explicit_mixed_pick()?;
        if self.edit_instances.is_some() || path.len() != self.edit_path.len()
            || self.modeling.revision().is_none() || self.modeling.document_id().is_none()
            || !pick.matches(&self.selected) || !self.idle_context_pick()
            || self.terrain_viewport_tool().is_some() || self.solid_text_placement()
        {
            return None;
        }
        let mut ids = Vec::new();
        for p in pick.parts() {
            let owner = self.layer_owner(&p.id)?;
            if !owner.editable || owner.hidden || owner.locked || owner.kind != "group" {
                return None;
            }
            if p.closed() {
                if owner.placement.is_some() || p.has_geometry() || self.terrain_group(&p.id) {
                    return None;
                }
                ids.push(p.id.as_str());
            } else if owner.placement.is_none() || !p.has_geometry() || !self.editable_member_rows(p) {
                return None;
            }
        }
        if ids.is_empty() || ids.len() == self.selected.len()
            || !path.is_empty() && ids.len() > formo_api::MAX_STEPS
        {
            return None;
        }
        // Check the entire open path and the direct rows, not descendants
        // inside a selected container. Keep original pick order for undo.
        let mut pending: std::collections::HashSet<_> = path.iter().chain(&self.selected).collect();
        if pending.len() != path.len() + self.selected.len() {
            return None;
        }
        let writable: std::collections::HashSet<_> = self.layers.iter()
            .filter(|l| l.visible && !l.locked).map(|l| l.name.as_str()).collect();
        // The kernel requires the default layer for every loose companion,
        // even if every individual edge and face has an explicit layer.
        if !writable.contains(formo_api::DEFAULT_LAYER) {
            return None;
        }
        for row in &self.outliner_groups {
            if !pending.remove(&row.id) {
                continue;
            }
            if row.depth > path.len() || row.parent.as_ref() != path[..row.depth].last()
                || row.depth < path.len() && (path[row.depth] != row.id || row.component)
                || row.hidden || row.locked || row.picture || row.billboard
                || row.solid_text || row.protected_text || !writable.contains(row.layer.as_str())
            {
                return None;
            }
            if pending.is_empty() {
                return Some(ids);
            }
        }
        None
    }

    // Count closed candidates before checking permissions so an unavailable
    // second group never falls through to the single-group command.
    #[cfg(not(target_arch = "wasm32"))]
    fn multiple_closed_owners(&self) -> bool {
        self.selected.len() > 1 && self.selected.iter()
            .filter_map(|id| self.layer_owner(id))
            .filter(|o| o.kind == "group" && o.placement.is_none())
            .nth(1).is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn ungroup_targets(&self) -> Option<Vec<&str>> {
        if self.multiple_closed_owners() {
            self.check_ungroup_many().ok()
        } else {
            self.mixed_ungroup_target().map(|id| vec![id])
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_ungroup_many(&self) -> Result<Vec<&str>, &'static str> {
        use formo_api::MAX_GROUP_MEMBERS;
        let limit = self.t(
            "Select at most 255 groups with up to 255 direct members in total.",
            "一次最多炸开 255 个组，直属成员总数不能超过 255。",
        );
        let ordinary = self.t(
            "Select ordinary top-level groups. Subgroups and component instances stay intact. Leave components unselected.",
            "请选择顶层普通组。子组和组件实例会保留，请勿直接选中组件。",
        );
        let protected = self.t(
            "Check members, linked instances and layers for hidden or locked content. Check for protected geometry or references.",
            "请检查组内成员、关联实例和图层是否隐藏或锁定，以及几何或引用是否受保护。",
        );
        if !self.edit_path.is_empty() || !self.python_console.edit_ids.is_empty()
            || self.edit_instances.is_some()
        {
            return Err(self.t(
                "Exit group or component editing before exploding several groups.",
                "请先退出组或组件编辑，再炸开多个组。",
            ));
        }
        if !self.hidden_selection.is_empty() {
            return Err(protected);
        }
        let pick = self.part_selection.as_deref();
        if !self.multiple_closed_owners() || !self.mixed_geometry_only() || self.modeling.revision().is_none()
            || self.modeling.document_id().is_none() || !self.idle_context_pick()
            || self.terrain_viewport_tool().is_some() || self.solid_text_placement()
            || pick.is_some_and(|p| !p.matches(&self.selected))
        {
            return Err(ordinary);
        }
        let mut pending: std::collections::HashSet<_> = self.selected.iter().collect();
        if pending.len() != self.selected.len() {
            return Err(ordinary);
        }
        let mut targets = Vec::new();
        let mut parts = pick.map(|p| p.parts());
        let mut budget = 131_072usize;
        for id in &self.selected {
            let owner = self.layer_owner(id).ok_or(ordinary)?;
            if !owner.editable || owner.hidden || owner.locked || owner.depth != 0 {
                return Err(protected);
            }
            let part = parts.as_mut().and_then(|rows| rows.next());
            if owner.kind != "group" {
                return Err(ordinary);
            }
            if part.is_some_and(|p| !p.vertices.is_empty()) {
                return Err(self.t(
                    "Deselect explicit vertices before exploding groups.",
                    "请先取消单独选中的顶点，再炸开多个组。",
                ));
            }
            if owner.placement.is_none() {
                if targets.len() == MAX_GROUP_MEMBERS {
                    return Err(limit);
                }
                if self.terrain_group(id) || part.is_some_and(|p| !p.closed() || p.has_geometry()) {
                    return Err(ordinary);
                }
                targets.push(id.as_str());
                continue;
            }
            // A complete loose mesh is still a companion. ID-only picks
            // resolve the actual edges and faces once, at dispatch.
            if let Some(p) = part {
                if p.closed() || !p.has_geometry() {
                    return Err(ordinary);
                }
                budget = budget.checked_sub(p.edges.len() + p.faces.len()).ok_or_else(|| self.t(
                    "Select at most 131,072 loose edges and faces in total.",
                    "伴选的散边和面总数不能超过 131,072。",
                ))?;
                if !self.editable_member_rows(p) || p.whole && self.viewport.copy_source(id)
                    .is_none_or(|s| !s.selection_covers_mesh(p.edges.len(), p.faces.len()))
                {
                    return Err(protected);
                }
            } else if self.viewport.editable_source(std::slice::from_ref(id)).is_none() {
                return Err(protected);
            }
        }
        if targets.len() < 2 {
            return Err(ordinary);
        }
        let writable: std::collections::HashSet<_> = self.layers.iter()
            .filter(|l| l.visible && !l.locked).map(|l| l.name.as_str()).collect();
        let check_row = |row: &api::OutlinerGroup| {
            if row.picture || row.billboard || row.solid_text || row.protected_text {
                return Err(self.t(
                    "Leave groups containing images or 3D text out of this selection.",
                    "请取消选择含图片或三维文字的组。",
                ));
            }
            if row.hidden || row.locked || !writable.contains(row.layer.as_str()) {
                return Err(protected);
            }
            Ok(())
        };
        // Parent-first snapshot, before display sorting. Verify the full
        // selected subtrees, but only direct members change parent.
        let mut remaining = MAX_GROUP_MEMBERS;
        let mut ancestors = Vec::new();
        let mut rows = self.outliner_groups.iter().peekable();
        while !pending.is_empty() {
            let root = rows.next().ok_or(ordinary)?;
            if !pending.remove(&root.id) {
                continue;
            }
            check_row(root)?;
            if root.component || root.depth != 0 || root.parent.is_some() {
                return Err(ordinary);
            }
            let has_children = rows.peek().is_some_and(|row| row.depth > 0);
            if self.layer_owner(&root.id).ok_or(ordinary)?.placement.is_some() {
                if has_children {
                    return Err(ordinary);
                }
                // A local pick was checked element by element above. An
                // outliner/Select All ID represents every edge and face.
                if pick.is_none() && root.release_blocked {
                    return Err(protected);
                }
                continue;
            }
            if !has_children {
                return Err(ordinary);
            }
            ancestors.clear();
            ancestors.push(root.id.as_str());
            while let Some(child) = rows.next_if(|row| row.depth > 0) {
                if child.depth == 1 {
                    remaining = remaining.checked_sub(1).ok_or(limit)?;
                }
                ancestors.truncate(child.depth);
                if ancestors.len() != child.depth
                    || child.parent.as_deref() != ancestors.last().copied()
                {
                    return Err(ordinary);
                }
                check_row(child)?;
                let branch = rows.peek().is_some_and(|row| row.depth > child.depth);
                if child.component && (branch || child.definition.is_none()) {
                    return Err(ordinary);
                }
                if child.release_blocked || child.component && !child.nested_source {
                    return Err(protected);
                }
                if branch {
                    ancestors.push(child.id.as_str());
                }
            }
            if root.release_blocked {
                return Err(protected);
            }
        }
        Ok(targets)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn mixed_ungroup_target(&self) -> Option<&str> {
        if !self.mixed_geometry_only() || self.modeling.revision().is_none()
            || self.modeling.document_id().is_none() || !self.idle_context_pick()
            || self.terrain_viewport_tool().is_some() || self.solid_text_placement()
        {
            return None;
        }
        if let Some(pick) = self.part_selection.as_deref() {
            let mut remaining = 131_072usize;
            for row in pick.parts() {
                remaining = remaining.checked_sub(row.faces.len() + row.edges.len())?;
                if row.whole && !row.closed()
                    && !self.viewport.copy_source(&row.id)?
                        .selection_covers_mesh(row.edges.len(), row.faces.len())
                {
                    return None;
                }
            }
        }
        let id = self.mixed_group_target()?;
        let index = self.outliner_groups.iter().position(|g| g.id == id)?;
        let row = &self.outliner_groups[index];
        if row.component || self.terrain_group(id) || self.viewport.contains_picture(id) {
            return None;
        }
        // The outliner snapshot is parent-first, before any UI sorting.
        let mut children = self.outliner_groups[index + 1..].iter()
            .take_while(|g| g.depth > row.depth).peekable();
        children.peek()?;
        let blocked: std::collections::HashSet<_> = self.layers.iter()
            .filter(|l| !l.visible || l.locked).map(|l| l.name.as_str()).collect();
        if blocked.contains(formo_api::DEFAULT_LAYER) {
            return None;
        }
        // The component definition checks in release_blocked are specific
        // to multi-group release. Keep the existing single-wrapper rules.
        children.all(|g| !g.hidden && !g.locked && !g.picture && (g.component || !g.release_blocked)
            && !blocked.contains(g.layer.as_str())).then_some(id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn mixed_ungroup_rows(&self, ids: &[&str]) -> Option<crate::native::RetainedRows> {
        let targets: std::collections::HashSet<_> = ids.iter().copied().collect();
        if targets.is_empty() || targets.len() != ids.len() {
            return None;
        }
        // Ctrl+A and the outliner may retain only placement IDs. Resolve
        // those once at dispatch. Never expand an existing local pick.
        let pick = match &self.part_selection {
            Some(pick) => pick.clone(),
            None => match self.viewport.select_rows(&self.selected, false, &[], None)? {
                crate::viewport::BoundaryPick::Selected(pick) => pick,
                _ => return None,
            },
        };
        // Select All and tree picks only carry IDs. Resolving the visible
        // rows can sort the owners and promote a loose grip. Restore hits
        // in the original selection order, including the closed groups.
        let mut pending: std::collections::HashMap<_, _> = self.selected.iter()
            .enumerate().map(|(index, id)| (id, index)).collect();
        let mut hits: crate::api::SelectionHits = self.selected.iter()
            .map(|id| (id.clone(), None)).collect();
        let mut parts = std::collections::BTreeMap::new();
        let mut remaining = 131_072usize;
        for row in pick.parts() {
            let index = pending.remove(&row.id)?;
            if !row.vertices.is_empty() {
                return None;
            }
            if targets.contains(row.id.as_str()) {
                if !row.closed() || row.has_geometry() {
                    return None;
                }
                continue;
            }
            remaining = remaining.checked_sub(row.edges.len() + row.faces.len())?;
            if row.closed() || !row.has_geometry() {
                return None;
            }
            if self.part_selection.is_none()
                && (!self.viewport.copy_source(&row.id)?
                    .selection_covers_mesh(row.edges.len(), row.faces.len())
                    || !self.editable_member_rows(row))
            {
                return None;
            }
            hits[index].1 = Some(row.grip.anchor);
            parts.insert(row.id.clone(), row.elements());
        }
        if !pending.is_empty() || parts.is_empty() || parts.len() + ids.len() != self.selected.len() {
            return None;
        }
        Some(crate::native::RetainedRows::Ungroup {
            path: self.python_console.edit_ids.clone(),
            geometry: formo_core::model::CopiedSelection {
                whole: ids.iter().map(|&id| id.to_owned()).collect(),
                parts,
            },
            hits,
        })
    }

    fn can_enter_native(&self, id: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.viewport.contains_picture(id)
            && !self.outliner_groups.iter().any(|g| g.parent.as_deref() == Some(id)) {
            return false;
        }
        self.objects
            .iter()
            .any(|o| o.id == id && o.editable && !o.hidden && !o.locked)
            && (self
                .outliner_groups
                .iter()
                .any(|g| g.parent.as_deref() == Some(id))
                || self.edit_instances.is_none()
                    && self
                        .outliner_groups
                        .iter()
                        .any(|g| g.id == id && g.component))
    }

    fn edit_group(&mut self, ctx: &Context, entering: Option<String>) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let mut path = self.python_console.edit_ids.clone();
            if let Some(id) = entering {
                if !self.can_enter_native(&id) {
                    return;
                }
                path.push(id);
            } else if path.pop().is_none() {
                return;
            }
            self.native_scope(ctx, path, api::AfterScope::None);
            return;
        }
        let command = if let Some(id) = entering {
            json!({"op":"enter_group", "id":id})
        } else {
            json!({"op":"leave_group"})
        };
        self.command(ctx, command, Update::Context(api::AfterScope::None));
    }

    fn double_click_group_at(
        &mut self,
        ctx: &Context,
        id: Option<&str>,
        point: Option<egui::Pos2>,
    ) -> bool {
        let previous = self.group_click.take();
        if self.is_native() && !id.is_some_and(|id| self.can_enter_native(id)) {
            return false;
        }
        let Some(id) = id.filter(|id| {
            self.objects
                .iter()
                .any(|obj| obj.id == *id && obj.kind == "group" && obj.editable)
        }) else {
            return false;
        };
        let Some(point) = point else {
            return false;
        };
        let time = ctx.input(|input| input.time);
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

    #[cfg(not(target_arch = "wasm32"))]
    fn owner_rows(&self) -> &std::collections::HashMap<String, usize> {
        self.layer_owner_rows.get_or_init(|| {
            self.objects.iter().enumerate().map(|(i, o)| (o.id.clone(), i)).collect()
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn layer_owner(&self, id: &str) -> Option<&api::Object> {
        self.objects.get(*self.owner_rows().get(id)?).filter(|o| o.id == id)
    }

    fn selection_objects<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Object> {
        let rows = self.objects.as_slice();
        // Preserve ordered matches for service data and duplicate IDs. A
        // single pick alone should not allocate an index for the whole scene.
        #[cfg(not(target_arch = "wasm32"))]
        let rows = if self.is_native()
            && self.selected.len() + self.hidden_selection.len() > 1
            && self.owner_rows().len() == rows.len()
        {
            self.layer_owner(id).map_or(&[][..], std::slice::from_ref)
        } else {
            rows
        };
        rows.iter().filter(move |o| o.id == id)
    }

    fn layer_usage_unavailable(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        { false }
        #[cfg(not(target_arch = "wasm32"))]
        {
            use layer_filter::LayerState::{Unused, Used};
            // A complete tally always contains the default layer.
            self.session.is_some() && self.is_native()
                && matches!(self.layer_filter.state, Used | Unused)
                && self.layer_usage.used.is_empty()
        }
    }

    // The tally is document-wide. Changing the pick, scope, search text or
    // list order never requires another scan of the same revision.
    fn prepare_layer_usage(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if self.layer_usage_unavailable() {
            let (Some(host), Some(session), Some(revision)) =
                (&self.native, &self.session, self.modeling.revision())
            else { return false };
            let Some(usage) = host.layer_usage(session, revision) else { return false };
            self.layer_usage = usage;
        }
        true
    }

    /// Layer membership of the actual selection. Hierarchy, active layer and
    /// inherited display colors are separate properties of the layer panel.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn selection_layer_names(&self) -> std::collections::HashSet<String> {
        let mut names = std::collections::HashSet::new();
        let mut include = |name: &str| {
            if !name.is_empty() && !names.contains(name) {
                names.insert(name.to_owned());
            }
        };
        for id in &self.hidden_selection {
            if let Some(o) = self.layer_owner(id).filter(|o| o.hidden) {
                include(&o.layer);
            }
        }
        // Parts and selected IDs share the same order. Never promote a
        // stale subelement selection to its whole owner.
        if self.part_selection.as_ref().is_none_or(|p| p.matches(&self.selected)) {
            let mut parts = self.part_selection.iter().flat_map(|p| p.parts());
            for id in &self.selected {
                let part = parts.next();
                if let Some(p) = part.filter(|p| !p.whole) {
                    self.viewport.visit_part_layers(p, &mut include);
                    continue;
                }
                let Some(o) = self.layer_owner(id).filter(|o| o.editable && !o.hidden) else {
                    continue;
                };
                include(&o.layer);
                if !part.is_some_and(|p| p.closed()) {
                    for name in self.viewport.loose_layer_names(id) {
                        include(name);
                    }
                }
            }
        }
        if self.is_native() {
            self.annotations.visit_selected_layers(&mut include);
            self.viewport.visit_guide_layers(&self.selected_guides, &mut include);
            for picture in self.reference_selection() {
                include(&picture.layer);
            }
            if let Some((_, layer)) = self.selected_section_layer() {
                include(&layer);
            }
        }
        names
    }

    // A sheet can cover every edge and face and still carry an explicitly
    // selected vertex. Whole-placement assignment cannot retain that row.
    #[cfg(not(target_arch = "wasm32"))]
    fn local_layer_selection(&self) -> bool {
        self.local_selection() || !self.selected_guides.is_empty() || self.has_selected_annotations()
            || self.part_selection.as_ref().is_some_and(|pick| pick.parts().any(|p| !p.vertices.is_empty()))
    }

    fn local_selection(&self) -> bool {
        self.part_selection.as_ref().is_some_and(|p| p.partial())
            || matches!(
                self.gesture,
                Gesture::MoveLinked { .. }
                    | Gesture::MoveBoundary { .. }
                    | Gesture::MoveGuide { .. }
            )
    }

    fn begin_selection_change(&mut self) {
        if self.part_copy_blocked {
            self.clear_single_use_mode();
        }
        #[cfg(not(target_arch = "wasm32"))]
        { self.reference_image.selected.clear(); }
        #[cfg(not(target_arch = "wasm32"))]
        self.end_terrain_build();
        if matches!(self.tool, Tool::Scale | Tool::Move | Tool::Rotate) {
            self.last_drawing = None;
        }
        self.annotations.selected_plane = None;
        self.annotations.plane_row = None;
        self.command_notice = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.annotations.selected_labels.clear();
            self.annotations.selected_dimensions.clear();
            self.outliner_row = None;
            self.outliner_anchor = None;
        }
        self.selected_guides.clear();
        self.array_seed = None;
        self.part_selection = None;
        self.cancel_native_line();
        if self.busy {
            self.selected_while_busy = true;
        } else {
            self.cancel_transform();
        }
        self.focused_object = None;
    }

    fn hidden_part_hint(&self) -> &'static str {
        self.t(
            "Select hidden objects separately from loose geometry.",
            "请将隐藏对象与局部几何分开选择。",
        )
    }

    // The viewport has already applied the modifier to the visible hits.
    // Hidden rows only exist in the tree and must survive an additive pick.
    fn replace_visible_parts(
        &mut self,
        parts: Option<std::sync::Arc<crate::viewport::PartSelection>>,
        modifying: bool,
    ) -> bool {
        if modifying
            && !self.hidden_selection.is_empty()
            && parts.as_ref().is_some_and(|p| p.requires_element_rows())
        {
            self.error = Some(self.hidden_part_hint().into());
            return false;
        }
        self.begin_selection_change();
        if !modifying {
            self.hidden_selection.clear();
        }
        self.selected = parts.as_ref().map(|p| p.ids()).unwrap_or_default();
        self.part_selection = parts.filter(|p| p.requires_element_rows() || !p.parts().any(|row| row.closed()));
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_terrain_pick();
        self.error = None;
        true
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
        #[cfg(not(target_arch = "wasm32"))]
        self.follow_terrain_pick();
    }

    fn header(&mut self, ctx: &Context) {
        const MARGIN: i8 = 12;
        egui::TopBottomPanel::top("caption")
            .exact_height(chrome::CAPTION_HEIGHT)
            .frame(chrome::strip(ctx).inner_margin(egui::Margin::symmetric(MARGIN, 0)))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                let width = chrome::layout_width(ctx);
                let narrow = chrome::narrow_workspace(width);
                let compact = width < chrome::COMPACT_WIDTH;
                let labels = chrome::sidebar_labels(width, self.imports.navigation.sidebar_labels);
                let overflow = compact;
                let trailing_edge = bar.right() - chrome::WINDOW_CONTROLS_SPACE;
                // Keep room for Search through Language without eliding a short
                // English filename when all three workspace labels are visible.
                let actions_width = if overflow { 126.0 } else { 344.0 };
                let right = Rect::from_min_max(
                    egui::pos2(trailing_edge - actions_width, bar.top()),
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
                let brand_size = if compact { 32.0 } else { 38.0 };
                let menu_label = self.t("Main Menu", "主菜单");
                let brand_menu = if narrow {
                    let button = self.icons.image("foldline", brand_size).map_or_else(
                        || egui::Button::new("☰"),
                        egui::Button::image,
                    );
                    let response = leading.add_sized([38.0, 36.0], button.frame_when_inactive(false));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, menu_label)
                    });
                    response.on_hover_text(menu_label)
                } else {
                    // Align the mark with the tool rail when the full header fits.
                    let inset = if compact {
                        4.0
                    } else {
                        let rail = chrome::RailLayout::new(width, labels);
                        (rail.width() - brand_size) * 0.5 - f32::from(MARGIN)
                    };
                    leading.add_space(inset);
                    if let Some(icon) = self.icons.image("foldline", brand_size) {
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
                #[cfg(feature = "qa-benchmark")]
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-main-menu"), brand_menu.rect.center()));
                chrome::menu(&brand_menu)
                    .anchor(Rect::from_min_max(
                        brand_menu.rect.min,
                        egui::pos2(brand_menu.rect.right(), bar.bottom()),
                    ))
                    .show(|ui| self.main_menu(ui));
                vertical_rule(&mut leading, 28.0);
                leading.add_space(3.0);
                let status_font = FontId::proportional(if compact { 16.0 } else { 18.0 });
                let saved = self.t("✓ Saved", "✓ 已保存");
                let unsaved = self.t("Unsaved", "未保存");
                let status_text = labels && !compact;
                let status_width = if !status_text && self.session.is_some() {
                    28.0 + leading.spacing().item_spacing.x
                } else if self.session.is_some() {
                    let text_width = [saved, unsaved]
                        .into_iter()
                        .map(|status| {
                            leading.painter()
                                .layout_no_wrap(status.to_owned(), status_font.clone(), chrome::colors(ui).ink)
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
                            .layout_no_wrap((*label).to_owned(), FontId::proportional(mode_font), chrome::colors(ui).ink)
                            .size().x
                            + 37.0
                    })
                    .sum::<f32>()
                    + 4.0 * gap + 8.0
                    + if compact { 0.0 } else { 70.0 };
                let icon_mode_width = 3.0 * Self::caption_mode_size(compact).x + 4.0 * gap + 8.0;
                let mode_budget = (leading.available_width() - status_width - 80.0).max(0.0);
                let show_mode_text = labels && mode_budget >= text_mode_width;
                let mode_menu = mode_budget < icon_mode_width;
                let modes_width = if show_mode_text {
                    text_mode_width
                } else if !mode_menu {
                    icon_mode_width
                } else {
                    34.0 + 2.0 * gap + 8.0
                };
                let placeholder = self.untitled_label(&self.document_name, self.document_path.as_deref());
                let title = if self.document_name.is_empty() {
                    self.t("Untitled", "未命名")
                } else {
                    placeholder.unwrap_or(&self.document_name)
                };
                let caption_size = if compact { 17.0 } else { 20.0 };
                let title_padding = 16.0;
                let full_title_width = leading
                    .painter()
                    .layout_no_wrap(title.to_owned(), FontId::proportional(caption_size), chrome::colors(ui).ink)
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
                        chrome::colors(ui).ink,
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
                    let changed = self.dirty || placeholder.is_some();
                    let (status, color) = if changed {
                        (unsaved, chrome::colors(ui).marker)
                    } else {
                        (saved, chrome::colors(ui).ink)
                    };
                    let size = Vec2::new(status_width - gap, 38.0);
                    let response = if status_text {
                        leading.add_sized(
                            size,
                            egui::Label::new(RichText::new(status).color(color).font(status_font))
                                .truncate(),
                        )
                    } else {
                        let (rect, response) = leading.allocate_exact_size(size, egui::Sense::hover());
                        let center = rect.center();
                        if changed {
                            leading.painter().circle_filled(center, 5.0, color);
                        } else {
                            leading.painter().add(egui::Shape::line(
                                vec![
                                    center + Vec2::new(-6.0, 0.0),
                                    center + Vec2::new(-2.0, 4.0),
                                    center + Vec2::new(6.0, -4.0),
                                ],
                                Stroke::new(1.8_f32, color),
                            ));
                        }
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, status)
                        });
                        response
                    };
                    response.on_hover_text(status);
                }
                vertical_rule(&mut leading, 28.0);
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
                    } else if !compact {
                        leading.add_space(6.0);
                    }
                    for (icon, label, action, selected) in modes {
                        let enabled = action.is_none_or(|action| self.enabled(action, ctx));
                        let response = self.caption_action(
                            &mut leading, icon, label, enabled, show_mode_text, Some(selected),
                        );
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
                        if sheets {
                            self.menu_item(ui, Action::ExportModel);
                        }
                        self.workspace_exports(ui);
                        if chrome::menu_row(ui, self.t("中文", "English"), "", false, true)
                            .clicked()
                        {
                            ui.close();
                            self.switch_language();
                        }
                    });
                } else {
                    let language_hint = self.t("Switch to 中文", "切换到 English");
                    let language = if labels {
                        trailing
                            .add(egui::Button::new(self.t("中文", "English")).frame_when_inactive(false))
                            .on_hover_text(language_hint)
                    } else {
                        self.caption_action(&mut trailing, "globe", language_hint, true, false, None)
                    };
                    if language.clicked() {
                        self.switch_language();
                    }
                    vertical_rule(&mut trailing, 28.0);
                    let export = self.caption_action(
                        &mut trailing,
                        "file_export",
                        self.t("Export", "导出"),
                        self.session.is_some(),
                        labels,
                        None,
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
                        labels,
                        None,
                    );
                    chrome::menu(&share).show(|ui| {
                        ui.set_min_width(204.0);
                        for action in [Action::CopyPath, Action::ExportModel] {
                            self.menu_item(ui, action);
                        }
                    });
                }
                for (icon, action) in [("panel_browser", Action::TogglePanel), ("search", Action::Search)] {
                    let label = action.label(self);
                    let response = if !overflow && !labels {
                        self.caption_action(&mut trailing, icon, label, true, false, None)
                    } else {
                        self.icon_button(&mut trailing, icon, label, true)
                    };
                    if response.clicked() {
                        self.run(ctx, action);
                    }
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
            Stroke::new(1.0_f32, chrome::colors(ui).line),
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
                let fill = if ui.visuals().dark_mode && close {
                    egui::Color32::from_rgb(116, 48, 48)
                } else if close {
                    egui::Color32::from_rgb(247, 218, 218)
                } else {
                    chrome::colors(ui).line
                };
                controls.painter().rect_filled(response.rect, 0, fill);
            }
            if response.has_focus() {
                controls.painter().rect_stroke(
                    response.rect,
                    0,
                    Stroke::new(1.0_f32, chrome::colors(ui).ink),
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
            .frame(chrome::strip(ctx).inner_margin(egui::Margin::symmetric(18, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let field = self.value_label();
                    let active = field.is_some();
                    let value = if self.value_text.is_empty() && !self.busy {
                        self.confirmed_value.clone().or(field)
                    } else {
                        field
                    };
                    #[cfg(feature = "qa-benchmark")]
                    ctx.data_mut(|d| {
                        let shown = if self.confirmed_value.is_some()
                            && self.value_text.is_empty()
                            && !self.busy
                        {
                            value.as_ref().map(|v| v.1.clone()).unwrap_or_default()
                        } else {
                            String::new()
                        };
                        d.insert_temp(egui::Id::new("qa-confirmed-value"), shown);
                    });
                    let tape_control = self.tool == Tool::Tape && !active;
                    // Reserve the measurement field and Apply together. A changing
                    // hint, unit or translated label must not move the click target.
                    let gap = ui.spacing().item_spacing.x;
                    let value_width = (ui.available_width() * 0.26).round().clamp(196., 300.);
                    let controls_width = value.as_ref().map_or(0., |(label, _)| {
                        let label_width = ui.painter()
                            .layout_no_wrap((*label).to_owned(), FontId::proportional(16.), chrome::colors(ui).muted)
                            .size().x;
                        label_width + gap + value_width
                    }) + if tape_control { 152. } else { 0. };
                    let hint = if let Some(status) =
                        self.export_status().or_else(|| self.import_status(ctx))
                    {
                        status.to_owned()
                    } else if self.busy {
                        self.t("Working…", "正在处理…").to_owned()
                    } else if let Some((until, message)) = &self.command_notice
                        && ctx.input(|i| i.time) < *until
                    {
                        message.clone()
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
                            let mut hint = self
                                .tool_hint(ctx, chrome::narrow_workspace(chrome::layout_width(ctx)));
                            if self.is_native()
                                && self.tool == Tool::Select
                                && matches!(self.gesture, Gesture::Idle)
                                && !self.paste_pending
                                && self.enabled(Action::RepeatLast, ctx)
                                && let Some(title) = self.repeat_label()
                            {
                                let keys = self.shortcuts.label(Action::RepeatLast, ctx);
                                hint.push_str(&format!("  |  {title}"));
                                if !keys.is_empty() {
                                    hint.push_str(&format!("  {keys}"));
                                }
                            }
                            hint
                        }
                    };
                    let hint = if let Some(n) = self.edit_instances {
                        if self.chinese {
                            format!("编辑组件 · {n} 个实例  |  {hint}")
                        } else {
                            format!("Editing component · {n} instances  |  {hint}")
                        }
                    } else if self.is_native() && !self.edit_path.is_empty() {
                        format!(
                            "{} · {}  |  {hint}",
                            self.t("Editing group", "组内编辑"),
                            self.edit_path.last().unwrap()
                        )
                    } else {
                        hint
                    };
                    let (text, color) = self
                        .error
                        .as_ref()
                        .map_or((hint.as_str(), chrome::colors(ui).ink), |error| (error.as_str(), chrome::colors(ui).error));
                    let hint_width = (ui.available_width() - controls_width - gap).max(0.);
                    ui.allocate_ui_with_layout(
                        Vec2::new(hint_width, 34.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            // allocate_ui_with_layout otherwise shrinks to short hints.
                            // Label already shows the complete text when truncated.
                            ui.set_min_width(hint_width);
                            ui.add(
                                egui::Label::new(RichText::new(text).size(16.0).color(color))
                                    .truncate(),
                            );
                        },
                    );
                    if let Some((label, placeholder)) = value {
                        if active {
                            self.value_control(ui, label, &placeholder);
                        } else {
                            ui.label(RichText::new(label).size(16.).color(chrome::colors(ui).muted));
                            ui.add_sized([value_width, 34.], egui::Label::new(&placeholder).truncate());
                        }
                    }
                    if tape_control {
                        self.tape_mode_control(ui);
                    }
                });
            });
    }

    fn rail(&mut self, ctx: &Context) {
        let rail = chrome::RailLayout::new(
            chrome::layout_width(ctx),
            self.imports.navigation.sidebar_labels,
        );
        egui::SidePanel::left("rail")
            .exact_width(rail.width())
            .resizable(false)
            .frame(chrome::strip(ctx).inner_margin(rail.margin))
            .show(ctx, |ui| {
                chrome::tool_rail(
                    ui,
                    "workbench-tools",
                    self.rail_tools.len(),
                    self.chinese,
                    rail,
                    |ui| {
                        for slot in 0..self.rail_tools.len() {
                            let tool = self.rail_tools[slot];
                            let label = tool.label(self.chinese);
                            let response = ui.add_enabled(
                                self.enabled(Action::Tool(tool), ctx),
                                egui::Button::new("")
                                    .frame(false)
                                    .min_size(Vec2::splat(rail.tile)),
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
                                rail.labels.then(|| (label, FontId::proportional(18.0))),
                            );
                            let keys = self.shortcuts.label(Action::Tool(tool), ui.ctx());
                            // Several tools share artwork and some have no shortcut.
                            let hint = if keys.is_empty() {
                                label.to_owned()
                            } else if rail.labels {
                                keys
                            } else {
                                format!("{label}  ·  {keys}")
                            };
                            if chrome::sidebar_hint(response, hint, !rail.labels).clicked() {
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
        self.sync_view_geometry(false);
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

    fn caption_mode_size(compact: bool) -> Vec2 {
        if compact {
            Vec2::new(34.0, 32.0)
        } else {
            Vec2::new(54.0, 42.0)
        }
    }

    fn caption_action(
        &self,
        ui: &mut Ui,
        icon: &str,
        label: &str,
        enabled: bool,
        text: bool,
        workspace: Option<bool>,
    ) -> egui::Response {
        let compact = chrome::layout_width(ui.ctx()) < chrome::COMPACT_WIDTH;
        let response = if text {
            let caption = RichText::new(label).size(if compact { 16.0 } else { 17.0 });
            let button = egui::Button::opt_image_and_text(
                self.icons.image(icon, 24.0),
                Some(caption.into()),
            );
            if let Some(selected) = workspace {
                let background = ui.painter().add(egui::Shape::Noop);
                let response = ui.add_enabled(
                    enabled,
                    button
                        .min_size(Vec2::new(0.0, Self::caption_mode_size(compact).y))
                        .fill(egui::Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                );
                ui.painter().set(
                    background,
                    chrome::horizontal_control_background(&response, response.rect, selected),
                );
                response
            } else {
                ui.add_enabled(enabled, button.frame_when_inactive(false))
            }
        } else {
            let size = if workspace.is_some() {
                Self::caption_mode_size(compact)
            } else {
                Vec2::new(44.0, 42.0)
            };
            ui.add_enabled(enabled, |ui: &mut Ui| {
                use egui::emath::GuiRounding;
                // Image::paint_at snaps to physical pixels. Use the same grid
                // for the hit target and its highlighted background.
                let (id, allocated) = ui.allocate_space(size);
                let rect = ui.layout().align_size_within_rect(size, allocated);
                let rect = rect.round_to_pixels(ui.pixels_per_point());
                let response = ui.interact(rect, id, egui::Sense::click());
                ui.painter().add(chrome::horizontal_control_background(
                    &response, rect, workspace == Some(true),
                ));
                let center = rect.center();
                if icon == "globe" {
                    let stroke = Stroke::new(1.5_f32, ui.visuals().text_color());
                    ui.painter().circle_stroke(center, 9.5, stroke);
                    ui.painter()
                        .add(egui::Shape::ellipse_stroke(center, Vec2::new(4.0, 9.5), stroke));
                    ui.painter().hline(center.x - 9.5..=center.x + 9.5, center.y, stroke);
                } else if let Some(image) = self.icons.image(icon, 26.0) {
                    image.paint_at(ui, Rect::from_center_size(center, Vec2::splat(26.0)));
                }
                response
            })
        };
        response.widget_info(|| match workspace {
            Some(selected) => {
                egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, label)
            }
            None => egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label),
        });
        chrome::sidebar_hint(response, label, !text)
    }

    fn commands(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("commands")
            .exact_height(chrome::COMMAND_HEIGHT)
            .frame(chrome::strip(ctx))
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
                    self.section_box_switch(ui, ctx, cell);
                });
            });
    }

    fn section_box_switch(&mut self, ui: &mut Ui, ctx: &Context, cell: f32) {
        let action = Action::ToggleSectionBox;
        if !action.visible(self) || ui.available_width() < cell {
            return;
        }
        let on = self.active_section_box().is_some();
        let enabled = self.enabled(action, ctx);
        let label = action.label(self);
        let button = self
            .icons
            .image("section_box_cut", 36.)
            .map_or_else(|| egui::Button::new(label), egui::Button::image);
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.add_sized([cell, 46.], button.frame_when_inactive(on).selected(on))
            })
            .inner;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, label)
        });
        #[cfg(feature = "qa-benchmark")]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-box-switch"), response.rect.center()));
        if response.on_hover_text(label).clicked() {
            self.run(ctx, action);
        }
    }

    fn common_commands(&mut self, ui: &mut Ui, ctx: &Context) -> f32 {
        ui.spacing_mut().item_spacing.x = 0.0;
        let width = chrome::layout_width(ctx);
        let narrow = chrome::narrow_workspace(width);
        let cell: f32 = if narrow { 65.0 }
            else if width < chrome::COMPACT_WIDTH { 66.0 } else { 68.0 };
        // Eight common commands, two dividers and the leading inset.
        let gap = if narrow { 8.0 } else { 18.0 };
        let fixed = 4.0 + 2.0 * (2.0 * gap + 1.0);
        let cell = cell.min(((ui.available_width() - fixed) / 8.0).max(44.0));
        ui.add_space(4.0);
        for (icon, action) in [
            ("new_file", Action::New),
            ("open_folder", Action::Open),
            ("save", Action::Save),
            ("undo", Action::Undo),
            ("redo", Action::Redo),
        ] {
            if action == Action::Undo {
                command_divider(ui, gap);
            }
            if self.command_button(ui, icon, action.label(self), self.enabled(action, ctx),
                cell, &self.shortcuts.label(action, ctx)) {
                self.run(ctx, action);
            }
        }
        command_divider(ui, gap);
        cell
    }

    fn command_dropdown(&self, ui: &mut Ui, icon: &str, label: &str, width: f32, enabled: bool) -> egui::Response {
        let response = ui.add_enabled(
            enabled,
            egui::Button::new("").frame_when_inactive(false)
                .min_size(Vec2::new(width, 46.0)),
        );
        // On very small windows keep the chevron clear of the artwork.
        let center = response.rect.center() - Vec2::X * (29.0 - width / 2.0).max(0.0);
        if let Some(image) = self.icons.image(icon, 36.0) {
            image.paint_at(ui, Rect::from_center_size(center, Vec2::splat(36.0)));
        }
        #[cfg(feature = "qa-benchmark")]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new(format!("qa-command-{icon}")), response.rect.center())
        });
        let mark = response.rect.right_center() - Vec2::X * 8.5;
        ui.painter().add(egui::Shape::convex_polygon(
            vec![mark + Vec2::new(-4.0, -2.0), mark + Vec2::new(4.0, -2.0), mark + Vec2::new(0.0, 3.0)],
            if enabled { chrome::colors(ui).ink } else { chrome::colors(ui).muted }, Stroke::NONE,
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
        self.inspector_open.unwrap_or(!chrome::narrow_workspace(chrome::layout_width(ctx)))
    }

    fn start_workspace(&mut self, ui: &mut Ui) {
        let center = ui.available_rect_before_wrap();
        ui.allocate_ui_with_layout(center.size(), Layout::top_down(Align::Center), |ui| {
            ui.add_space((center.height() * 0.35 - 25.0).max(0.0));
            if self.busy {
                ui.heading(self.t("Opening FORMO…", "正在打开 FORMO…"));
                if !self.is_native() {
                    ui.label(self.t("Connecting to the modeling service.", "正在连接建模服务。"));
                }
                ui.spinner();
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() || self.projects.started() && self.error.is_none() {
                if let Some(error) = &self.error {
                    let message = RichText::new(error).color(chrome::colors(ui).error);
                    ui.add(egui::Label::new(message).selectable(true).wrap());
                }
                ui.label(RichText::new(self.t("Open a project", "打开项目")).font(chrome::medium(24.0)));
                ui.add_space(7.0);
                ui.label(
                    RichText::new(self.t(
                        "Open a FORMO project or create a model.",
                        "打开已有的 FORMO 工程，或新建模型。",
                    ))
                    .color(chrome::colors(ui).muted),
                );
                ui.add_space(21.0);
                ui.spacing_mut().item_spacing.x = 16.0;
                let size = Vec2::new(126.0, 42.0);
                let width = 2.0 * size.x + ui.spacing().item_spacing.x;
                ui.allocate_ui_with_layout(
                    Vec2::new(width.min(ui.available_width()), size.y),
                    Layout::left_to_right(Align::Center).with_main_wrap(true),
                    |ui| {
                        if ui
                            .add(chrome::dialog_primary(Action::Open.label(self)).min_size(size))
                            .clicked()
                        {
                            self.run(ui.ctx(), Action::Open);
                        }
                        if ui
                            .add(chrome::dialog_secondary(Action::New.label(self)).min_size(size))
                            .clicked()
                        {
                            self.run(ui.ctx(), Action::New);
                        }
                    },
                );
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
            if ui
                .add(chrome::dialog_primary(self.t("Reconnect", "重新连接")))
                .clicked()
            {
                self.connect(ui.ctx());
            }
            if let Some(error) = &self.error {
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width().min(420.), 34.),
                    Layout::top_down(Align::Min),
                    |ui| {
                        chrome::section(ui, "connection-error", self.t("Error details", "错误详情"), false, |ui| {
                            let message = RichText::new(error).color(chrome::colors(ui).error);
                            ui.add(egui::Label::new(message).selectable(true).wrap());
                        });
                    },
                );
            }
        });
    }

    fn view_strip(&mut self, ui: &mut Ui) {
        egui::TopBottomPanel::top("views")
            .exact_height(chrome::VIEW_STRIP_HEIGHT)
            .frame(chrome::strip(ui.ctx()).fill(chrome::colors(ui).panel).inner_margin(egui::Margin {
                left: if self.views.is_empty() { 22 } else { 6 },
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
                            .layout_no_wrap(view.name.clone(), font, chrome::colors(ui).ink)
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
        #[cfg(not(target_arch = "wasm32"))]
        self.begin_outliner_input(ctx);
        self.tape_hover_requested = false;
        let control_press = crate::CONTROL_PRESS.replace(false);
        let alt_press = crate::ALT_PRESS.replace(false);
        // An editor, popup or interrupted frame must consume an Alt hold. Only
        // restore the pending tap when this gesture actually gets plane input.
        let rotated_tap = ctx.input(|i| self.plane.rotated_alt_tap(i, alt_press));
        let pending_alt = self.plane.rotated_alt;
        self.plane.cancel_rotated_alt();
        let mut alt_tap = std::mem::take(&mut self.alt_tap);
        self.alt_tap.consume_hold(ctx.input(|i| i.modifiers.alt));
        let drawing_line = self.is_native()
            && self.tool == Tool::Line
            && matches!(self.gesture, Gesture::Line { .. } | Gesture::Inset { .. });
        let starting_line =
            self.is_native() && self.tool == Tool::Line && matches!(self.gesture, Gesture::Idle);
        let moving = self.is_native() && self.tool == Tool::Move && self.gesture.moving_freely();
        if !drawing_line && !moving {
            self.line_inference = Default::default();
            if !starting_line || !self.line_locks.has_start_reference() {
                self.line_locks.release();
            }
        }
        // A modal, text editor or lost focus consumes the held key. Restore
        // the previous inference only when this frame still accepts line input.
        let mut locks = self.line_locks;
        let shift = ctx.input(|i| i.modifiers.shift);
        self.line_locks.begin_frame(shift, false);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.request_document_action(ctx, DocumentAction::Close);
            }
        }
        if self.annotation_modal()
            || self.solid_text_modal()
            || (self.is_native() && self.preview_active())
        {
            return;
        }
        // egui releases focus before dispatching Escape. A pending measurement
        // gets the first Escape so the user can retry from the same pick.
        let editing_text = drafting::cancelling_field(ctx)
            || (self.is_native()
                && self.tool != Tool::Zoom
                && !self.value_text.is_empty()
                && ctx.input(|i| i.key_pressed(Key::Escape))
                && ctx.memory(|m| m.had_focus_last_frame(Self::value_field_id())))
            || ctx
                .memory(|memory| memory.focused())
                .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
        #[cfg(not(target_arch = "wasm32"))]
        if self.plugin_keyboard(ctx, editing_text) {
            return;
        }
        let uninterrupted = ctx.input(|i| self.uninterrupted_input(i));
        #[cfg(not(target_arch = "wasm32"))]
        self.walkthrough_keyboard(
            ctx,
            uninterrupted && !editing_text && !self.document_modal() && !self.delivery.modal()
                && self.dialog.is_none() && self.confirm.is_none() && !self.tools_open
                && !self.busy && !egui::Popup::is_any_open(ctx),
        );
        if !uninterrupted {
            self.end_selection_clicks();
            self.paint_sample_press = false;
            self.control_tap.consume_hold(ctx.input(|i| i.modifiers.ctrl));
            return;
        }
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
        if self.tool == Tool::Zoom && !self.value_text.is_empty() && self.confirm.is_none()
            && !self.busy && !egui::Popup::is_any_open(ctx)
            && (!editing_text || ctx.memory(|m| m.has_focus(Self::value_field_id())))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.cancel_lens_input();
            ctx.memory_mut(|m| m.surrender_focus(Self::value_field_id()));
            return;
        }
        if editing_text || self.confirm.is_some() || self.busy {
            // The status length field is part of this same gesture. It may
            // keep an existing Shift constraint, never acquire one while typing.
            if (drawing_line || moving)
                && shift
                && editing_text
                && !self.busy
                && self.confirm.is_none()
                && locks.direction().is_some()
                && ctx.memory(|m| m.has_focus(Self::value_field_id()))
            {
                locks.begin_frame(true, true);
                self.line_locks = locks;
            }
            self.control_tap
                .consume_hold(ctx.input(|i| i.modifiers.ctrl));
            return;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        if !popup_open
            && (self.plane_row_key(ctx) || self.layer_row_key(ctx) || self.outliner_row_key(ctx))
        {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !popup_open && self.tracing_path() && self.trace_keyboard(ctx) {
            return;
        }
        if !popup_open && self.is_native() && self.tool == Tool::Paint {
            ctx.input(|i| {
                // A sample starts on mouse down. Releasing Alt before the
                // button must never turn that click into a paint operation.
                let press = i.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary, pressed: true, modifiers, ..
                    } => Some(modifiers.alt),
                    _ => None,
                });
                if let Some(alt) = press {
                    self.paint_sample_press = alt;
                } else if !i.pointer.primary_down() && !i.pointer.primary_released() {
                    self.paint_sample_press = false;
                }
                // A plain press may already follow the tap in this frame.
                // single_release rejects an actual Alt+button chord.
                if alt_tap.single_release(alt_press, i.modifiers, &i.events, true)
                    && (press == Some(false) || !i.pointer.any_down() && !i.pointer.any_released())
                {
                    self.paint_sample_armed = !self.paint_sample_armed;
                }
            });
            self.alt_tap = alt_tap;
        } else if !popup_open && (drawing_line || starting_line || moving) {
            if (drawing_line || moving)
                && ctx.input(|i| alt_tap.single_release(alt_press, i.modifiers, &i.events, true))
            {
                self.line_inference =
                    if moving && self.line_inference == crate::viewport::LineInference::Off {
                        crate::viewport::LineInference::All
                    } else {
                        self.line_inference.next()
                    };
            }
            self.alt_tap = alt_tap;
            locks.begin_frame(
                shift,
                self.viewport.axis_lock.is_none()
                    // Ctrl requests a face cut at the constrained first point.
                    && ctx.input(|i| !i.modifiers.alt && (starting_line || moving || !i.modifiers.ctrl) && !i.modifiers.mac_cmd),
            );
            self.line_locks = locks;
        }
        if !popup_open {
            self.annotation_axis_keys(ctx);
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
                let linked_toggle = self.is_native()
                    && (matches!(self.gesture, Gesture::MoveLinked { .. })
                        || matches!(self.gesture, Gesture::MoveBoundary { .. }) && self.part_selection.is_some());
                if toggled && self.gesture.section_motion().is_none()
                    && (linked_toggle
                        || !self.gesture.linked()
                            && !matches!(self.gesture, Gesture::MoveBoundary { .. }))
                {
                    if self.tool == Tool::Tape {
                        self.change_tape_mode();
                        self.tape_hover_requested =
                            self.is_native() && self.tape_mode == TapeMode::Lines;
                    } else if self.tool == Tool::Bevel {
                        self.bevel.step_measure();
                    } else {
                        self.alternate_mode = !self.alternate_mode;
                        self.confirmed_value = None;
                        if matches!(
                            self.tool,
                            Tool::Circle | Tool::Rectangle | Tool::Line | Tool::Extrude | Tool::Move | Tool::Rotate
                        ) {
                            self.last_drawing = None;
                        }
                        if self.is_native() && matches!(self.tool, Tool::Move | Tool::Rotate) {
                            self.toggle_part_copy(linked_toggle);
                            if self.part_copy_blocked {
                                // A shortcut in this same Ctrl hold must not
                                // turn a rejected copy into a move on release.
                                self.control_tap.consume_hold(input.modifiers.ctrl);
                            }
                        }
                    }
                }
            } else {
                self.control_tap = Default::default();
            }
            // An arrow before the first digit still locks a model axis.
            // Arrows after that digit move the measurement cursor instead.
            let value_input = self.take_value_input(input);
            if self.tool.has_plane() && !popup_open && input.focused
                && !self.tools_open && self.annotation_viewport_tool().is_none()
                && !self.paste_pending && !self.component_placement_active()
            {
                if self.tool == Tool::RotatedRectangle && self.is_native()
                    && let Gesture::Sketch { start, second } = self.gesture
                {
                    self.plane.rotated_alt = pending_alt;
                    if rotated_tap {
                        if let Some(base) = second {
                            if self.plane.rotated_baseline.take().is_none() {
                                self.plane.rotated_baseline = self.value_point.and_then(|cursor| {
                                    crate::viewport::width_baseline(start, base, cursor.display().position)
                                });
                            }
                        } else {
                            self.plane.rotated_pinned = !self.plane.rotated_pinned;
                            self.viewport.axis_lock = None;
                        }
                    }
                }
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
                    if *key == Key::ArrowDown && drawing_line && self.viewport.axis_lock.is_none() {
                        if !repeat
                            && let Gesture::Line { points, .. } | Gesture::Inset { points, .. } =
                                &self.gesture
                            && let Some(start) = points.last()
                        {
                            self.line_locks.down(start.normal);
                        }
                        return false;
                    }
                    let axis = match key {
                        Key::ArrowRight => ModelAxis::X,
                        Key::ArrowLeft => ModelAxis::Y,
                        Key::ArrowUp => ModelAxis::Z,
                        _ => return true,
                    };
                    if !repeat {
                        self.line_locks.release();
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
            if let Some(events) = value_input {
                // An earlier Enter must not submit or discard this value.
                input.events.retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Key { .. }));
                input.events.extend(events);
                return None;
            }
            // Leave Escape for egui to close its popup. Consuming it here
            // leaves an invisible click target over the next viewport pick.
            if popup_open && input.key_pressed(Key::Escape) {
                return None;
            }
            if self.tool == Tool::Select
                && (input.pointer.primary_pressed() || self.viewport.has_model_press())
                && let Some(escape) = input.events.iter().position(|e| matches!(e,
                    egui::Event::Key { key: Key::Escape, pressed: true, modifiers, .. }
                        if modifiers.matches_logically(egui::Modifiers::NONE)))
            {
                let fresh = input.events[..escape].iter().rev().find_map(|e| match e {
                    egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed, .. } => Some(*pressed),
                    _ => None,
                }) == Some(true);
                let placing = self.placement_tool().is_some() || self.precise_scale_viewport_tool().is_some()
                    || self.solid_viewport_tool().is_some() || self.texture_position.open()
                    || self.follow_me.is_some();
                #[cfg(not(target_arch = "wasm32"))]
                let placing = placing || self.walkthrough.open() || self.tracing_path()
                    || self.terrain_viewport_tool().is_some();
                if placing && (fresh || self.viewport.has_model_press()) {
                    // Don't let a canceled placement start an ordinary selection.
                    // The tool itself is canceled by the normal Escape path below.
                    if fresh {
                        input.events.retain(|e| !matches!(e, egui::Event::PointerButton {
                            button: egui::PointerButton::Primary, pressed: true, ..
                        }));
                    }
                    self.viewport.consume_model_press();
                } else if fresh {
                    // The owning viewport will consume Escape after hit-testing.
                    self.end_selection_clicks();
                    return None;
                }
            }
            if input.consume_key(egui::Modifiers::NONE, Key::Escape) {
                if self.cancel_divider_drag() {
                    return None;
                }
                if self.tool == Tool::Select
                    && (input.pointer.primary_down() || input.pointer.primary_released())
                    && !input.pointer.middle_down()
                    && self.viewport.cancel_selection_box()
                {
                    self.end_selection_clicks();
                    return None;
                }
                self.confirmed_value = None;
                if self.cancel_precise_scale() {
                    return None;
                }
                if self.follow_me.take().is_some() {
                    self.error = None;
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if !self.reference_selection().is_empty() && matches!(self.gesture, Gesture::Idle) {
                    if self.alternate_mode && matches!(self.tool, Tool::Move | Tool::Rotate) {
                        self.clear_single_use_mode();
                        self.viewport.cancel_model_press();
                        self.error = None;
                        return None;
                    }
                    self.reference_image.selected.clear();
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
                if self.cancel_terrain_step() {
                    return None;
                }
                if matches!(self.tool, Tool::Zoom | Tool::ZoomWindow)
                    && self.viewport.cancel_navigation()
                {
                    return None;
                }
                if self.cancel_component_placement() || self.is_native() && self.cancel_component_replacement() {
                    return None;
                }
                if self.cancel_solid_text_placement() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.close_blender_preview() {
                    return None;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if (!self.annotations.selected_labels.is_empty()
                    || !self.annotations.selected_dimensions.is_empty())
                    && self.tool == Tool::Move
                {
                    self.viewport.cancel_model_press();
                    self.set_tool(Tool::Select);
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
                if self.tool == Tool::Paint && (self.paint_sample_armed || self.paint_sample_press) {
                    self.paint_sample_armed = false;
                    self.paint_sample_press = false;
                    self.viewport.cancel_model_press();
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
                #[cfg(not(target_arch = "wasm32"))]
                if self.rotating_from_move && self.tool == Tool::Rotate {
                    self.viewport.cancel_model_press();
                    self.set_tool(Tool::Move);
                    return None;
                }
                if self.last_drawing.take().is_some() && matches!(self.gesture, Gesture::Idle | Gesture::PickLinked) {
                    self.value_text.clear();
                    self.error = None;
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
                if self.line_locks.release() || self.viewport.axis_lock.take().is_some() {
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
            let action = self.shortcuts.consume(input, os, |action| {
                action != Action::Search && action.visible(self)
            })?;
            // Both tree and viewport selection can resolve only on release.
            // Between press and release a frame may contain only a shortcut.
            if self.is_native()
                && (input.pointer.primary_down()
                    || input.pointer.secondary_down()
                    || input.events.iter().any(|e| matches!(e, egui::Event::PointerButton { .. })))
            {
                match action {
                    Action::MakeGroup | Action::Explode => {
                        self.error = Some(self.t(
                            "Finish selecting, then group or ungroup again.",
                            "请先完成选择，再执行建组或解组。",
                        ).into());
                        return None;
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Action::AlignFace => return None,
                    Action::RepeatLast | Action::Cut | Action::Copy | Action::Paste
                    | Action::PasteInPlace | Action::Delete | Action::Hide | Action::Show
                    | Action::Lock | Action::Unlock | Action::MakeComponent | Action::MakeUnique
                    | Action::EnterGroup
                    | Action::SplitComponent | Action::FlipAlong(_) | Action::ReverseFaces
                    | Action::OrientFaces | Action::SoftenEdges | Action::HardenEdges
                    | Action::FillLoops | Action::Solid(_) => return None,
                    _ => {}
                }
            }
            Some(action)
        });
        // Enter belongs to the measurement being opened this frame.
        // A tool-level Enter would apply its previous settings instead.
        if self.value_focus && action.is_none() {
            return;
        }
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
            #[cfg(not(target_arch = "wasm32"))]
            if action == Action::Delete
                && self.is_native()
                && self.tool == Tool::Select
                && self.selected.is_empty()
                && !self.enabled(action, ctx)
                && !self.paste_pending
                && !popup_open
                && !self.sheets_active()
                && ctx.input(|i| i.focused && !i.pointer.any_down() && i.pointer.hover_pos().is_some())
            {
                // Keyboard dispatch precedes layout. Only this frame's active
                // model pane can supply a hit, never a pick from a prior frame.
                let frame = ctx.cumulative_frame_nr();
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("formo-hover-delete"), frame));
                return;
            }
            let start_guide = self.is_native() && action == Action::Tool(Tool::Tape);
            self.run(ctx, action);
            if start_guide && self.tool == Tool::Tape {
                self.tape_hover_requested = self.tape_mode == TapeMode::Lines;
            }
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
        self.drafting.modal()
            || self.units_modal()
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

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn header_follows_sidebar_labels_and_keeps_workspace_icons_by_the_file() {
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, String::new()).unwrap();
    app.session = Some("header-test".into());
    app.document_name = "Cabin.fm".into();
    app.chinese = false;
    let mut last_position = [None; 2];
    for (width, labels) in [
        (1680.0, false), (1680.0, true), (2200.0, false), (2200.0, true), (700.0, true),
    ] {
        app.imports.navigation.sidebar_labels = labels;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width, 960.0))),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.header(ctx));
        let has_text = |label: &str| {
            output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label)
            })
        };
        let icon_rect = |name: &str| {
            let image = app.icons.image(name, 26.0).unwrap();
            let egui::ImageSource::Texture(texture) = image.source(&ctx) else {
                panic!("missing caption texture for {name}");
            };
            let item = output.shapes.iter().find(|s| s.shape.texture_id() == texture.id)
                .unwrap_or_else(|| panic!("missing caption icon for {name} at {width}"));
            let rect = item.shape.visual_bounding_rect();
            assert!(item.clip_rect.contains_rect(rect), "{name} clipped at {width}");
            rect
        };
        assert!(has_text("Cabin.fm"));
        for text in ["Model", "Present", "Sheets", "Share", "Export", "中文", "✓ Saved"] {
            assert_eq!(has_text(text), labels && width != 700.0, "{text} at {width}");
        }
        let model = icon_rect("model");
        let palette = chrome::context_colors(&ctx);
        assert!(output.shapes.iter().any(|s| {
            let egui::Shape::Vec(parts) = &s.shape else { return false };
            let [egui::Shape::Rect(fill), egui::Shape::Rect(mark), ..] = parts.as_slice() else {
                return false;
            };
            fill.fill == palette.active && fill.rect.contains_rect(model)
                && mark.fill == palette.marker
                && mark.rect == Rect::from_min_size(fill.rect.min, Vec2::new(fill.rect.width(), 3.0))
        }), "missing workspace fill or top marker at {width}, labels {labels}");
        assert!(model.right() < icon_rect("present").left());
        assert!(icon_rect("present").right() < icon_rect("sheet_pages").left());
        if width == 700.0 {
            assert!(icon_rect("sheet_pages").right() < icon_rect("search").left());
            icon_rect("panel_options");
        } else {
            // A translated status can be wide. Check the gap to the end of
            // the file block and verify that widening the window leaves it fixed.
            let anchor = if labels { "✓ Saved" } else { "Cabin.fm" };
            let end = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == anchor => {
                    Some(s.shape.visual_bounding_rect().right())
                }
                _ => None,
            }).unwrap();
            let gap = model.left() - end;
            assert!((0.0..=96.0).contains(&gap), "gap after {anchor} at {width}: {gap}");
            if let Some(previous) = last_position[labels as usize].replace(model.left()) {
                assert!((previous - model.left()).abs() <= 1.0);
            }
            assert!(icon_rect("share_model").right() < icon_rect("file_export").left());
            let globe = output.shapes.iter().any(|s| matches!(s.shape, egui::Shape::Ellipse(_)));
            assert_eq!(globe, !labels);
            if !labels {
                assert_eq!(model.size(), Vec2::splat(26.0));
                let backgrounds: Vec<_> = output.shapes.iter()
                    .map(|s| s.shape.visual_bounding_rect())
                    .filter(|r| r.contains(model.center()))
                    .collect();
                assert!(backgrounds.iter().any(|rect|
                    rect.size() == Vec2::new(54.0, 42.0) && rect.center() == model.center()
                ), "icon {model:?}, backgrounds {backgrounds:?}");
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn header_localizes_a_new_project_without_renaming_a_saved_file() {
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.session = Some("header-test".into());
    app.imports.navigation.sidebar_labels = true;
    for name in ["未命名.fm", "Untitled.fm"] {
        app.document_name = name.into();
        for saved in [false, true] {
            app.document_path = saved.then(|| PathBuf::from(name));
            for chinese in [true, false] {
                app.chinese = chinese;
                let expected = if saved { name } else { app.t("Untitled.fm", "未命名.fm") };
                assert_eq!(app.document_label(), expected);
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1463., 823.))),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| app.header(ctx));
                let shown = |text: &str| output.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text && !t.galley.elided)
                });
                assert!(shown(expected), "missing or clipped {expected}, saved={saved}, Chinese={chinese}");
                assert_eq!(shown(app.t("✓ Saved", "✓ 已保存")), saved);
                assert_eq!(shown(app.t("Unsaved", "未保存")), !saved);
                assert_eq!(app.document_name, name);
                assert!(!app.dirty);
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn header_keeps_workspace_actions_clear_of_long_titles_and_search() {
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, String::new()).unwrap();
    app.session = Some("header-test".into());
    app.document_name = format!("{}.fm", "住宅改造方案 Apartment renovation ".repeat(4));
    for (width, height, scale) in [
        (819., 600., 1.), (820., 600., 1.), (1449., 900., 1.), (1450., 900., 1.),
        (1280., 720., 0.875), (1920., 1080., 1.125),
    ] {
        if ctx.zoom_factor() != scale {
            // egui resizes the previous frame on the first pass at a new scale.
            ctx.set_zoom_factor(scale);
            let _ = ctx.run(Default::default(), |_| {});
        }
        for (chinese, labels) in [(false, true), (true, true), (false, false), (true, false)] {
            app.chinese = chinese;
            app.imports.navigation.sidebar_labels = labels;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO, Vec2::new(width, height) / scale,
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| app.header(ctx));
            let title = output.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == app.document_name => Some(t),
                _ => None,
            }).expect("missing project name");
            assert!(title.galley.elided);
            let mut end = title.pos.x + title.galley.size().x;
            for icon in ["model", "present", "sheet_pages", "search", "panel_browser"] {
                let image = app.icons.image(icon, 26.).unwrap();
                let egui::ImageSource::Texture(texture) = image.source(&ctx) else { panic!() };
                let item = output.shapes.iter().find(|s| s.shape.texture_id() == texture.id)
                    .unwrap_or_else(|| panic!("missing {icon} at {width}, labels {labels}"));
                let rect = item.shape.visual_bounding_rect();
                assert!(rect.left() > end && item.clip_rect.contains_rect(rect),
                    "{icon} overlaps or clips at {width}, labels {labels}, Chinese {chinese}");
                end = rect.right();
            }
            if width / scale >= chrome::COMPACT_WIDTH {
                for label in if chinese {
                    ["模型", "演示", "图纸", "导出", "分享"]
                } else {
                    ["Model", "Present", "Sheets", "Export", "Share"]
                } {
                    let visible = output.shapes.iter().any(|s| {
                        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label
                            && !t.galley.elided && t.galley.rows.len() == 1
                            && s.clip_rect.contains_rect(Rect::from_min_size(t.pos, t.galley.size())))
                    });
                    assert_eq!(visible, labels, "{label} at {width}");
                }
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn toolbar_geometry_in_the_native_workbench_tracks_labels_and_window_size() {
    use eframe::App;
    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    let mut frame = eframe::Frame::_new_kittest();
    for (width, height, labels, tile, icon) in [
        (1920., 1080., false, 90., 45.),
        (1920., 1080., true, 108., 45.),
        (1680., 960., false, 80., 40.),
        (1280., 720., false, 70., 35.),
        (1280., 720., true, 84., 35.),
        (760., 640., true, 70., 35.),
    ] {
        app.imports.navigation.sidebar_labels = labels;
        app.imports.navigation.interface_theme = if labels || width == 1680. {
            chrome::InterfaceTheme::Light
        } else {
            chrome::InterfaceTheme::Dark
        };
        app.imports.navigation.accent = chrome::Accent::Blue;
        app.imports.navigation.window_temperature_kelvin = 4500;
        chrome::apply_appearance(&ctx, app.imports.navigation);
        let mut output = egui::FullOutput::default();
        for _ in 0..4 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO, Vec2::new(width, height) / ctx.zoom_factor(),
                )),
                ..Default::default()
            };
            output = ctx.run(raw, |ctx| app.update(ctx, &mut frame));
        }
        // The central panel and view strip are the real edges of the canvas.
        // This catches a growing inspector, an extra toolbar row or a new inset.
        let scale = ctx.zoom_factor();
        let left = if labels && width >= 820. { 132. } else { 108. };
        let right = if width < 820. { 0. } else if width == 1280. { 366. } else { 402. };
        let bounds = Rect::from_min_max(
            egui::pos2(left, 126.),
            egui::pos2(width / scale - right, height / scale - 48.),
        );
        let palette = chrome::context_colors(&ctx);
        for (fill, expected) in [
            (palette.canvas, bounds),
            (palette.panel, Rect::from_min_size(bounds.min, Vec2::new(bounds.width(), 47.))),
        ] {
            assert!(output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(r) if r.fill == fill
                    && (r.rect.min - expected.min).abs().max_elem() <= 1.0
                    && (r.rect.max - expected.max).abs().max_elem() <= 1.0)
            }), "workbench at {width} × {height}, labels {labels}, expected {expected:?}");
        }
        let image = app.icons.rail_image("select").unwrap();
        let egui::ImageSource::Texture(texture) = image.source(&ctx) else {
            panic!("missing select texture");
        };
        let icon_rect = output.shapes.iter()
            .find(|s| s.shape.texture_id() == texture.id)
            .unwrap_or_else(|| panic!("selection tool at {width}"))
            .shape.visual_bounding_rect();
        // The SVG has a 20-unit drawing inside a 24-unit box.
        assert!((icon_rect.width() * scale * 20. / 24. - icon).abs() < 0.9);
        assert!(output.shapes.iter().any(|s| {
            let bounds = s.shape.visual_bounding_rect();
            bounds.contains_rect(icon_rect)
                && (bounds.size() * scale - Vec2::splat(tile)).abs().max_elem() < 0.1
        }), "missing {tile} square behind {icon_rect:?} at {width}");
        assert_eq!(ctx.zoom_factor(), icon / 40.);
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
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        use egui::Event::{
            PointerButton as Button, PointerGone, PointerMoved, Touch, WindowFocused,
        };
        use egui::PointerButton::Primary;

        // egui hit-tests a whole input batch at its final pointer position. A
        // complete click and a later hover can otherwise trigger different
        // controls. Deliver the hover on the next frame unless superseded.
        let hover = self.deferred_hover.take();
        if !raw.focused
            || raw
                .events
                .iter()
                .any(|e| matches!(e, PointerGone | WindowFocused(false) | Touch { .. }))
        {
            return;
        }
        if let Some(pos) = hover
            && !raw
                .events
                .iter()
                .any(|e| matches!(e, PointerMoved(_) | Button { .. }))
        {
            raw.events.insert(0, PointerMoved(pos));
        }

        // Leave drags, held buttons and chords on the normal capture path.
        let mut buttons = raw
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| match event {
                Button {
                    button,
                    pressed,
                    pos,
                    ..
                } => Some((i, *button, *pressed, *pos)),
                _ => None,
            });
        let Some((down, Primary, true, start)) = buttons.next() else {
            return;
        };
        let Some((up, Primary, false, end)) = buttons.next() else {
            return;
        };
        if up + 1 == raw.events.len()
            || buttons.next().is_some()
            || ctx.input(|i| i.pointer.any_down())
        {
            return;
        }
        let limit = ctx.options(|o| o.input_options.max_click_dist);
        if start.distance(end) > limit
            || raw.events[down + 1..up]
                .iter()
                .any(|e| matches!(e, PointerMoved(pos) if start.distance(*pos) > limit))
        {
            return;
        }
        let mut released = false;
        raw.events.retain(|event| {
            released |= matches!(event, Button { pressed: false, .. });
            if released && let PointerMoved(pos) = event {
                self.deferred_hover = Some(*pos);
                return false;
            }
            true
        });
        if self.deferred_hover.is_some() {
            ctx.request_repaint();
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        chrome::fit_workspace(ctx);
        // Observe cancellation before any shortcut or dialog consumes Escape.
        #[cfg(not(target_arch = "wasm32"))]
        self.check_pending_tool(ctx);
        let narrow = chrome::narrow_workspace(chrome::layout_width(ctx));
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
        self.icons.sync_theme(ctx);
        self.poll_drafting(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_layer_template(ctx);
        self.poll_entity_properties(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_solid_inspector(ctx);
        self.accept_file_drop(ctx);
        #[cfg(windows)]
        self.poll_ndof(ctx);
        self.poll_shortcuts(ctx);
        self.poll_solid_check(ctx);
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
                .frame(egui::Frame::new().fill(chrome::context_colors(ctx).canvas))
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
        #[cfg(any(target_arch = "wasm32", test))]
        if self.pending_download.is_some() {
            self.download_confirmation(ctx);
            return;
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
                    self.document_label()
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
    #[cfg(any(target_arch = "wasm32", test))]
    fn download_confirmation(&mut self, ctx: &Context) {
        if ctx.input(|input| input.key_pressed(Key::Escape)) {
            self.resolve_download(ctx, false);
            return;
        }
        chrome::modal(ctx, "download_confirmation", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 410.0));
            chrome::dialog_title(ui, self.t("Check your download", "确认文件已下载"));
            if let Some((_, name)) = &self.pending_download {
                ui.label(name.to_string_lossy().as_ref());
            }
            ui.label(self.t(
                "Check that the file finished downloading before continuing. If it was blocked or cancelled, keep editing.",
                "请先检查文件是否已下载完成。如果下载被拦截或取消，请继续编辑。",
            ));
            chrome::dialog_actions(ui, |ui| {
                if ui.add(chrome::dialog_primary(self.t("File saved", "确认已保存"))).clicked() {
                    self.resolve_download(ctx, true);
                }
                if ui.add(chrome::dialog_secondary(self.t("Keep editing", "继续编辑"))).clicked() {
                    self.resolve_download(ctx, false);
                }
            });
        });
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn resolve_download(&mut self, ctx: &Context, confirmed: bool) {
        if let Some((sequence, name)) = self.pending_download.take() {
            // Follow the same sequence and edit-stamp checks as a disk save.
            let result = Ok(confirmed.then_some(name));
            let _ = self.client.0.send(Event::Saved(sequence, result, None));
            ctx.request_repaint();
        }
    }

    fn cancel_document_confirmation(&mut self) {
        self.confirm = None;
        #[cfg(any(target_arch = "wasm32", test))]
        {
            self.picked_web_model = None;
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod web_save_tests {
    use super::*;

    fn edited(ctx: &Context) -> Workbench {
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, String::new()).unwrap();
        app.projects = projects::Projects::with_store(Err(std::io::Error::other("no disk")));
        app.chinese = false;
        app.mark_document_changed();
        app
    }

    #[test]
    fn cancelled_or_failed_browser_download_keeps_the_dirty_document() {
        let ctx = Context::default();
        let mut app = edited(&ctx);
        for failure in [false, true] {
            app.after_save = Some(DocumentAction::Open);
            app.picked_web_model = Some(api::PickedFile {
                name: "replacement.fm".into(), path: None, bytes: vec![1],
            });
            let reply = app.begin_save(&ctx);
            if failure {
                reply.browser_download(Err("blocked".into()));
            } else {
                reply.browser_download(Ok(Some("original.fm".into())));
                app.received(&ctx, None);
                assert!(app.pending_download.is_some() && app.busy && app.dirty);
                assert!(app.picked_web_model.is_some());
                app.resolve_download(&ctx, false);
            }
            app.received(&ctx, None);
            assert!(app.dirty && app.document_edits.dirty() && !app.busy);
            assert!(app.after_save.is_none() && app.picked_web_model.is_none());
            assert!(app.pending_download.is_none() && app.saving_document.is_none());
            assert_eq!(app.error.is_some(), failure);
        }
    }

    #[test]
    fn browser_download_confirmation_only_applies_to_the_requested_save_point() {
        let ctx = Context::default();
        let mut app = edited(&ctx);
        let old = app.begin_save(&ctx);
        let current = app.begin_save(&ctx);
        app.after_save = Some(DocumentAction::Close);
        old.browser_download(Ok(Some("old.fm".into())));
        app.received(&ctx, None);
        assert!(app.pending_download.is_none() && app.busy && app.dirty);
        current.browser_download(Ok(Some("current.fm".into())));
        app.received(&ctx, None);
        assert!(!app.closing && app.dirty);
        app.mark_document_changed();
        app.resolve_download(&ctx, true);
        app.received(&ctx, None);
        assert!(app.dirty && !app.closing && !app.busy);
        assert!(matches!(app.confirm.take(), Some(DocumentAction::Close)));
        app.after_save = Some(DocumentAction::Close);
        app.begin_save(&ctx).browser_download(Ok(Some("current.fm".into())));
        app.received(&ctx, None);
        assert!(app.dirty && !app.closing && app.busy);
        // Exercise the English button at the same size as qa/workbench/release.cjs.
        let pos = egui::pos2(900., 520.);
        for (frame, press) in [None, None, Some(true), Some(false)].into_iter().enumerate() {
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if let Some(pressed) = press {
                events.push(egui::Event::PointerButton {
                    pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default(),
                });
            }
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1500., 900.))),
                events,
                time: Some(frame as f64 * 0.10),
                ..Default::default()
            }, |ctx| app.download_confirmation(ctx));
        }
        app.received(&ctx, None);
        assert!(!app.dirty && app.closing && !app.busy);
    }
}

fn vertical_rule(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0, chrome::colors(ui).line);
}

fn command_divider(ui: &mut Ui, gap: f32) {
    ui.add_space(gap);
    vertical_rule(ui, 28.0);
    ui.add_space(gap);
}
