use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Align2, Context, FontId, Key, Layout, Rect, RichText, Stroke, Ui, UiBuilder, Vec2,
};
use eframe::egui_wgpu::RenderState;
use serde_json::{Value, json};

use crate::{
    api::{self, Event, Layer, Material, Object, SavedView, Snapshot, Update},
    chrome::{self, CANVAS, INK, Icons, LINE, MARKER, MUTED, PANEL, PAPER},
    viewport::{ConstructionPoint, View, Viewport, ViewportCursor},
};

#[cfg(target_arch = "wasm32")]
use crate::web_cursor::{self, Cursor as WebCursor};

#[path = "actions.rs"]
mod actions;
#[path = "annotations.rs"]
pub(crate) mod annotations;
#[path = "appearance.rs"]
pub(crate) mod appearance;
#[path = "bevel.rs"]
pub(crate) mod bevel;
#[cfg(not(target_arch = "wasm32"))]
#[path = "bim.rs"]
mod bim;
#[path = "camera_settings.rs"]
pub(crate) mod camera_settings;
#[path = "components.rs"]
mod components;
#[path = "delivery.rs"]
mod delivery;
#[cfg(not(target_arch = "wasm32"))]
#[path = "extensions.rs"]
mod extensions;
#[path = "imports.rs"]
mod imports;
#[path = "inspector.rs"]
mod inspector;
#[path = "materials.rs"]
mod materials;
#[path = "modeling_tools.rs"]
mod modeling_tools;
#[cfg(windows)]
#[path = "photo_match.rs"]
pub(crate) mod photo_match;
#[path = "presentation.rs"]
mod presentation;
#[cfg(not(target_arch = "wasm32"))]
#[path = "project_store.rs"]
mod project_store;
#[cfg(not(target_arch = "wasm32"))]
#[path = "projects.rs"]
mod projects;
#[path = "sheets.rs"]
pub(crate) mod sheets;
#[path = "shortcuts.rs"]
mod shortcuts;
#[cfg(not(target_arch = "wasm32"))]
#[path = "terrain.rs"]
pub(crate) mod terrain;
#[path = "units.rs"]
pub(crate) mod units;
#[path = "view_grid.rs"]
mod view_grid;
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

pub struct Workbench {
    #[cfg(windows)]
    caption: crate::windows_frame::Caption,
    endpoint: String,
    client: (Sender<Event>, Receiver<Event>),
    modeling: api::ModelingApi,
    #[cfg(target_arch = "wasm32")]
    initial_session: Option<api::InitialSession>,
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
    save_as: bool,
    after_save: Option<DocumentAction>,
    closing: bool,
    #[cfg(not(target_arch = "wasm32"))]
    projects: projects::Projects,
    objects: Vec<Object>,
    materials: Vec<Material>,
    material_library: materials::Materials,
    selected: Vec<String>,
    focused_object: Option<String>,
    editable_edges: Vec<String>,
    edit_path: Vec<String>,
    group_click: Option<(String, egui::Pos2, f64)>,
    can_undo: bool,
    can_redo: bool,
    can_group: bool,
    can_paste: bool,
    delivery: Delivery,
    presentation: presentation::Presentation,
    components: components::Components,
    annotations: annotations::Annotations,
    appearance: appearance::Appearance,
    sheets: sheets::Sheets,
    #[cfg(not(target_arch = "wasm32"))]
    bim: bim::Bim,
    #[cfg(not(target_arch = "wasm32"))]
    terrain: terrain::Terrain,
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
    panel: Panel,
    focus_outliner: bool,
    search: String,
    layer_search: String,
    layer_focus: Option<String>,
    layers: Vec<Layer>,
    active_layer: String,
    views: Vec<SavedView>,
    tool: Tool,
    gesture: Gesture,
    bevel: bevel::Bevel,
    camera_open: bool,
    shortcuts: shortcuts::Shortcuts,
    pending_gesture: Option<Gesture>,
    tools_open: bool,
    command_search: String,
    focus_commands: bool,
    dialog: Option<Dialog>,
    paint_material: Option<String>,
    tape_mode: TapeMode,
    control_down: bool,
    control_tap: bool,
    alternate_mode: bool,
    scale_uniform: bool,
    shift_down: bool,
    circle_sides: usize,
    polygon_sides: usize,
    arc_segments: usize,
    value_text: String,
    value_focus: bool,
    value_point: Option<ConstructionPoint>,
    value_eye: [f32; 3],
    value_offset: f32,
    value_extrusion: f32,
    current_view: Option<String>,
    confirm: Option<DocumentAction>,
}

impl Workbench {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        endpoint: String,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, endpoint)?;
        app.connect(&cc.egui_ctx);
        Ok(app)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn new_web(
        cc: &eframe::CreationContext<'_>,
        modeling: api::ModelingApi,
        initial_session: api::InitialSession,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let mut app = Self::build(cc, String::new())?;
        app.modeling = modeling;
        app.initial_session = Some(initial_session);
        app.begin();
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
            endpoint: endpoint.trim_end_matches('/').to_owned(),
            client: mpsc::channel(),
            modeling: Default::default(),
            #[cfg(target_arch = "wasm32")]
            initial_session: None,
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
            save_as: false,
            after_save: None,
            closing: false,
            #[cfg(not(target_arch = "wasm32"))]
            projects: projects::Projects::default(),
            objects: Vec::new(),
            materials: Vec::new(),
            material_library: materials::Materials::default(),
            selected: Vec::new(),
            focused_object: None,
            editable_edges: Vec::new(),
            edit_path: Vec::new(),
            group_click: None,
            can_undo: false,
            can_redo: false,
            can_group: true,
            can_paste: false,
            delivery: Delivery::default(),
            presentation: presentation::Presentation::default(),
            components: components::Components::default(),
            annotations: annotations::Annotations::default(),
            appearance: appearance::Appearance::default(),
            sheets: sheets::Sheets::default(),
            #[cfg(not(target_arch = "wasm32"))]
            bim: bim::Bim::default(),
            #[cfg(not(target_arch = "wasm32"))]
            terrain: terrain::Terrain::default(),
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
            panel: Panel::Structure,
            focus_outliner: false,
            search: String::new(),
            layer_search: String::new(),
            layer_focus: None,
            layers: Vec::new(),
            active_layer: String::new(),
            views: Vec::new(),
            tool: Tool::Select,
            gesture: Gesture::default(),
            bevel: bevel::Bevel::default(),
            camera_open: false,
            shortcuts: shortcuts::Shortcuts::load(ctx.os()),
            pending_gesture: None,
            tools_open: false,
            command_search: String::new(),
            focus_commands: false,
            dialog: None,
            paint_material: None,
            tape_mode: TapeMode::default(),
            control_down: false,
            control_tap: false,
            alternate_mode: false,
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
            self.projects.schedule_backup();
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("formo"))
        {
            let _ = canvas.set_attribute("data-dirty", if dirty { "true" } else { "false" });
        }
    }

    fn connect(&mut self, ctx: &Context) {
        self.begin();
        self.modeling.snapshot(
            api::initial_session_request(&self.endpoint),
            Update::Replaced,
            self.client.0.clone(),
            ctx.clone(),
        );
    }

    fn session_url(&self, operation: &str) -> Option<String> {
        self.session
            .as_ref()
            .map(|id| format!("{}/api/session/{id}/{operation}", self.endpoint))
    }

    fn command(&mut self, ctx: &Context, mut command: Value, update: Update) {
        if let Some(session) = self.session.as_ref().filter(|_| !self.busy) {
            let url = format!("{}/api/session/{session}", self.endpoint);
            if let Some(slot) = self.extra_pane() {
                command["pane"] = json!(slot);
            }
            self.begin();
            self.modeling
                .command(url, command, update, self.client.0.clone(), ctx.clone());
        }
    }

    fn edit(&mut self, ctx: &Context, command: Value) {
        let op = command["op"].as_str();
        let select_result = matches!(
            op,
            Some(
                "line"
                    | "rectangle"
                    | "circle"
                    | "polygon"
                    | "extrude"
                    | "push_pull"
                    | "offset"
                    | "make_group"
                    | "paste"
                    | "component_place"
            )
        ) || op == Some("move") && command["copy"].as_bool() == Some(true);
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
            DocumentAction::Demo => self.command(ctx, json!({"op": "demo"}), Update::Replaced),
            DocumentAction::Open => {
                #[cfg(target_arch = "wasm32")]
                if let Some(file) = self.picked_web_model.take() {
                    self.begin();
                    self.open_web_model(ctx, file);
                    return;
                }
                self.begin();
                api::pick_file(self.client.0.clone(), ctx.clone());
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

    fn save(&mut self, ctx: &Context) {
        if !self.edit_path.is_empty() {
            self.command(
                ctx,
                json!({"op":"leave_all_groups"}),
                Update::Context { save: true },
            );
            return;
        }
        let parameters = self.view_save_parameters();
        if let Some(url) = self
            .session_url(&format!("download?{parameters}"))
            .filter(|_| !self.busy)
        {
            self.begin();
            api::download(url, self.client.0.clone(), ctx.clone());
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
        self.cancel_transform();
        self.pending_gesture = None;
        self.error = Some(error);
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
        self.set_dirty(true);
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
                            self.before_project_snapshot(&snapshot);
                            self.apply_snapshot(snapshot, update, render);
                            #[cfg(not(target_arch = "wasm32"))]
                            self.after_project_snapshot(ctx);
                            if matches!(update, Update::Replaced | Update::Opened) {
                                self.check_video(ctx);
                            }
                            if matches!(update, Update::Context { save: true }) {
                                self.save(ctx);
                            }
                        }
                        Err(error) => {
                            self.pending_gesture = None;
                            self.pending_open_path = None;
                            self.after_save = None;
                            #[cfg(not(target_arch = "wasm32"))]
                            self.projects.failed();
                            self.error = Some(error);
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
                Event::Picked(Ok(None)) => self.busy = false,
                Event::Picked(Err(error)) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    self.projects.failed();
                    self.error = Some(error);
                }
                Event::Downloaded(result) => match result {
                    Ok(bytes) => {
                        let path = if self.save_as {
                            None
                        } else {
                            self.document_path.clone()
                        };
                        let name = if self.document_path.is_none()
                            && self.document_name == "Courtyard Pavilion.igz"
                        {
                            "Courtyard Pavilion - edited.igz".to_owned()
                        } else {
                            self.document_name.clone()
                        };
                        api::save_file(
                            name,
                            path,
                            bytes,
                            #[cfg(not(target_arch = "wasm32"))]
                            self.projects.inactive_paths(),
                            self.client.0.clone(),
                            ctx.clone(),
                        );
                    }
                    Err(error) => {
                        self.busy = false;
                        self.after_save = None;
                        self.error = Some(error);
                    }
                },
                Event::Saved(result) => {
                    self.busy = false;
                    let action = self.after_save.take();
                    match result {
                        Ok(Some(path)) => {
                            if !cfg!(target_arch = "wasm32") {
                                if let Some(name) = path.file_name() {
                                    self.document_name = name.to_string_lossy().into_owned();
                                }
                                self.document_path = Some(path);
                            }
                            self.set_dirty(false);
                            #[cfg(not(target_arch = "wasm32"))]
                            self.project_saved();
                            if let Some(action) = action {
                                self.apply_document_action(ctx, action);
                            }
                        }
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, update: Update, render: Option<&RenderState>) {
        let accept_selection = !self.selected_while_busy;
        self.transform_preview = None;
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
        let replaced = matches!(update, Update::Replaced | Update::Opened)
            || (new_document && matches!(update, Update::Resynced));
        if replaced {
            // Keep the prewarmed renderer when the first document arrives.
            self.reset_view_grid(render.filter(|_| self.session.is_some()));
            self.document_name = snapshot.name;
            self.document_path = self.pending_open_path.take();
        }
        self.session = Some(snapshot.session);
        self.can_undo = snapshot.can_undo;
        self.can_redo = snapshot.can_redo;
        self.can_group = snapshot.can_group;
        self.can_paste = snapshot.can_paste;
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
            self.invalidate_bim();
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
        self.layer_focus = self
            .layer_focus
            .take()
            .filter(|name| self.layers.iter().any(|layer| layer.name == *name));
        self.active_layer = snapshot.active_layer;
        self.views = snapshot.views;
        self.load_view_scenes(snapshot.current_view, snapshot.pane_views);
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
        self.bevel.invalidate(|id| {
            self.editable_edges.iter().any(|edge| edge == id)
                || self
                    .objects
                    .iter()
                    .any(|object| object.id == id && object.editable && !object.hidden)
        });
        self.materials = snapshot.materials;
        let previous_display = self.viewport.display;
        let refresh_appearance =
            snapshot.mesh.is_some() && snapshot.group_splices.is_none() && !snapshot.placement_only;
        if let Some(mesh) = snapshot.mesh {
            self.viewport
                .set_scene_update(mesh, snapshot.group_splices.as_deref());
            self.sync_view_geometry();
        }
        if refresh_appearance {
            self.load_view_appearance(snapshot.appearance, snapshot.pane_appearance, replaced);
        }
        let appearance_changed = previous_display != self.viewport.display;
        let line_closed =
            matches!(update, Update::Edited { line: true, .. }) && snapshot.selected.is_some();
        let changed_context =
            self.edit_path != snapshot.edit_path || matches!(update, Update::Context { .. });
        self.edit_path = snapshot.edit_path;
        let exists = |id: &String| {
            self.objects
                .iter()
                .any(|object| object.id == *id && object.editable)
                || self.editable_edges.contains(id)
        };
        if changed_context {
            self.selected.clear();
            self.focused_object = None;
            self.set_tool(Tool::Select);
        } else {
            self.selected.retain(exists);
            self.focused_object = self
                .focused_object
                .take()
                .filter(|id| self.objects.iter().any(|object| object.id == *id));
            if accept_selection
                && matches!(
                    update,
                    Update::Edited {
                        select_result: true,
                        ..
                    }
                )
            {
                let selection: Vec<_> = snapshot
                    .selection
                    .iter()
                    .filter(|id| exists(id))
                    .cloned()
                    .collect();
                if !selection.is_empty() {
                    self.selected = selection;
                    self.focused_object = None;
                }
            }
        }
        match update {
            Update::Replaced | Update::Opened => self.set_dirty(false),
            Update::Edited { .. } => self.set_dirty(true),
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
                    self.set_dirty(true);
                }
            }
            Update::Resynced => {
                self.pending_gesture = None;
                self.set_tool(Tool::Select);
                self.set_dirty(true);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Update::BimSelection => {
                self.set_tool(Tool::Select);
                if accept_selection {
                    self.selected = snapshot.selection;
                    self.focused_object = None;
                }
            }
            Update::Context { .. } | Update::Clipboard => {}
        }
        self.finish_gesture(line_closed);
        if replaced {
            self.selected.clear();
            self.focused_object = None;
            self.search.clear();
            self.layer_search.clear();
            self.layer_focus = None;
            self.paint_material = None;
            self.camera_open = false;
            self.set_tool(Tool::Select);
            self.viewport.set_view(View::Perspective);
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

    fn finish_gesture(&mut self, line_closed: bool) {
        if let Some(gesture) = self.pending_gesture.take() {
            self.viewport.axis_lock = None;
            self.value_point = None;
            self.gesture = if line_closed { Gesture::Idle } else { gesture };
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        self.transform_preview = None;
        self.viewport.cancel_navigation();
        self.viewport.axis_lock = None;
        self.cancel_component_placement();
        self.cancel_annotation();
        #[cfg(not(target_arch = "wasm32"))]
        self.cancel_terrain_placement();
        self.tool = tool;
        self.bevel.reset_targets();
        if tool == Tool::Bevel {
            self.camera_open = false;
            self.start_bevel();
        }
        self.delivery.notice = None;
        self.group_click = None;
        self.gesture = Gesture::default();
        self.error = None;
        self.control_down = false;
        self.control_tap = false;
        self.alternate_mode = false;
        self.scale_uniform = false;
        self.shift_down = false;
        self.value_text.clear();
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
        self.command(ctx, command, Update::Context { save: false });
    }

    fn double_click_group(&mut self, ctx: &Context, id: Option<&str>) -> bool {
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

    fn select(&mut self, ids: impl IntoIterator<Item = String>, modifiers: egui::Modifiers) {
        if self.busy {
            self.selected_while_busy = true;
        } else {
            self.cancel_transform();
        }
        self.focused_object = None;
        if !modifiers.shift && !modifiers.ctrl {
            self.selected.clear();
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
                let compact = width < chrome::COMPACT_WIDTH;
                let mode_visible = width >= 1130.0;
                let mode_center = bar.center_top() - Vec2::new(65.0, 0.0);
                let trailing_edge = bar.right() - chrome::WINDOW_CONTROLS_SPACE;
                let right = Rect::from_min_max(
                    egui::pos2(
                        trailing_edge - if compact { 232.0 } else { 350.0 },
                        bar.top(),
                    ),
                    egui::pos2(trailing_edge, bar.bottom()),
                );
                let left_end = if mode_visible {
                    mode_center.x - 8.0
                } else {
                    right.left()
                };
                let left = Rect::from_min_max(bar.min, egui::pos2(left_end, bar.bottom()));
                let row = Layout::left_to_right(Align::Center);
                let mut leading = ui.new_child(
                    UiBuilder::new()
                        .id_salt("project")
                        .max_rect(left)
                        .layout(row),
                );
                leading.set_clip_rect(left);
                leading.add_space(12.0);
                if let Some(icon) = self
                    .icons
                    .image("foldline", if compact { 32.0 } else { 40.0 })
                {
                    leading.add(icon);
                }
                leading.label(RichText::new("FORMO · 方墨").font(FontId::new(
                    if compact { 23.0 } else { 30.0 },
                    chrome::brand_family(),
                )));
                #[cfg(windows)]
                let brand_right = leading.cursor().left();
                let menu_label = self.t("Main Menu", "主菜单");
                let brand_menu = self.icon_button(&mut leading, "chevron_down", menu_label, true);
                chrome::menu(&brand_menu)
                    .anchor(Rect::from_min_max(
                        brand_menu.rect.min,
                        egui::pos2(brand_menu.rect.right(), bar.bottom()),
                    ))
                    .show(|ui| self.main_menu(ui));
                leading.add_space(if compact { 4.0 } else { 16.0 });
                vertical_rule(&mut leading, 34.0);
                leading.add_space(if compact { 4.0 } else { 12.0 });
                let status_width = if width >= 700.0 { 86.0 } else { 0.0 };
                let title_width = (leading.available_width() - status_width).clamp(0.0, 250.0);
                if title_width >= 36.0 {
                    let title = if self.document_name.is_empty() {
                        self.t("Model", "模型")
                    } else {
                        &self.document_name
                    };
                    let caption_size = if compact { 18.0 } else { 20.0 };
                    let button = leading
                        .scope(|ui| {
                            ui.spacing_mut().button_padding.x = 16.0;
                            ui.add_sized(
                                [title_width, 38.0],
                                egui::Button::new(RichText::new(title).size(caption_size))
                                    .truncate()
                                    .frame_when_inactive(false),
                            )
                        })
                        .inner;
                    let arrow = button.rect.right_center() - Vec2::new(8.0, 0.0);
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
                if status_width > 0.0 && self.session.is_some() {
                    let (status, color) = if self.dirty
                        || self.document_name == "Untitled.igz" && self.document_path.is_none()
                    {
                        (self.t("Unsaved", "未保存"), MARKER)
                    } else {
                        (self.t("✓ Saved", "✓ 已保存"), INK)
                    };
                    leading.label(RichText::new(status).color(color).size(if compact {
                        16.0
                    } else {
                        18.0
                    }));
                }
                if mode_visible {
                    let rect = Rect::from_min_size(mode_center, Vec2::new(242.0, bar.height()));
                    let mut mode =
                        ui.new_child(UiBuilder::new().id_salt("mode").max_rect(rect).layout(row));
                    vertical_rule(&mut mode, 34.0);
                    mode.add_space(9.0);
                    let label = mode
                        .horizontal_centered(|ui| {
                            if let Some(icon) = self.icons.image("model", 24.0) {
                                ui.add(icon);
                            }
                            ui.label(
                                RichText::new(self.t("Model", "模型"))
                                    .font(FontId::new(20.0, chrome::heading_family())),
                            );
                        })
                        .response
                        .rect;
                    mode.painter().hline(
                        label.x_range(),
                        bar.bottom() - 11.0,
                        Stroke::new(2.0_f32, INK),
                    );
                    if self.sheets_active() {
                        if mode
                            .interact(label, mode.id().with("model-mode"), egui::Sense::click())
                            .clicked()
                        {
                            self.close_sheets();
                        }
                        mode.label(RichText::new(self.t("Sheet Composer", "图纸编排")).size(17.0));
                    } else if self
                        .caption_action(
                            &mut mode,
                            "present",
                            self.t("Presentation", "演示"),
                            self.enabled(Action::Present, ctx),
                            true,
                        )
                        .clicked()
                    {
                        self.run(ctx, Action::Present);
                    }
                }
                let mut trailing = ui.new_child(
                    UiBuilder::new()
                        .id_salt("commands")
                        .max_rect(right)
                        .layout(Layout::right_to_left(Align::Center)),
                );
                if trailing
                    .add(egui::Button::new(self.t("中文", "English")).frame_when_inactive(false))
                    .clicked()
                {
                    self.chinese = !self.chinese;
                    self.viewport.set_chinese(self.chinese);
                    self.sync_view_geometry();
                }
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
                    for action in [
                        Action::ExportImage,
                        Action::ExportModel,
                        Action::ExportVideo,
                    ] {
                        self.menu_item(ui, action);
                    }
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
            .frame(chrome::strip().inner_margin(egui::Margin::symmetric(10, 0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let tab_width = (ctx.content_rect().width() * 0.22).clamp(104.0, 208.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(tab_width, 34.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("workbench-sheet-tabs")
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| ui.horizontal(|ui| self.sheet_tabs(ui)));
                        },
                    );
                    let controls_width = if self.value_label().is_some() {
                        282.0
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
                        self.tool_hint()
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
                                egui::Label::new(RichText::new(text).size(17.0).color(color))
                                    .truncate(),
                            )
                            .on_hover_text(text)
                        },
                    );
                    if self.tool == Tool::Tape {
                        self.tape_mode_control(ui);
                    } else if let Some((label, placeholder)) = self.value_label() {
                        self.value_control(ui, label, &placeholder);
                    }
                });
            });
    }

    fn rail(&mut self, ctx: &Context) {
        let width = chrome::rail_width(self.chinese);
        egui::SidePanel::left("rail")
            .exact_width(width)
            .resizable(false)
            .frame(chrome::strip().inner_margin(egui::Margin {
                left: chrome::RAIL_INSET,
                right: chrome::RAIL_INSET,
                top: 26,
                bottom: 6,
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let height = ((ctx.content_rect().height() - 173.0) / 8.0)
                        .floor()
                        .clamp(65.0, 96.0);
                    for tool in Tool::RAIL {
                        let label = tool.label(self.chinese);
                        let response = ui.add_enabled(
                            self.enabled(Action::Tool(tool), ctx),
                            egui::Button::new("").frame(false).min_size(Vec2::new(
                                width - 2.0 * f32::from(chrome::RAIL_INSET),
                                height,
                            )),
                        );
                        let selected = tool == self.tool;
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::Button,
                                response.enabled(),
                                selected,
                                label,
                            )
                        });
                        if selected {
                            chrome::accent(ui.painter(), response.rect);
                        } else if response.hovered() {
                            ui.painter()
                                .rect_filled(response.rect, 0, LINE.gamma_multiply(0.36));
                        }
                        if response.has_focus() {
                            ui.painter().rect_stroke(
                                response.rect.shrink(2.0),
                                0,
                                Stroke::new(1.0_f32, MUTED),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let center = response.rect.center();
                        let icon_center = center - Vec2::new(0.0, 12.0);
                        let icon = (height - 45.0).clamp(34.0, 48.0);
                        if let Some(image) = self.icons.image(tool.icon(), icon) {
                            image.paint_at(
                                ui,
                                Rect::from_center_size(icon_center, Vec2::splat(icon)),
                            );
                        }
                        ui.painter().text(
                            center + Vec2::new(0.0, 24.0),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(20.0),
                            if response.enabled() { INK } else { MUTED },
                        );
                        if response
                            .on_hover_text(self.shortcuts.label(Action::Tool(tool), ui.ctx()))
                            .clicked()
                        {
                            self.run(ctx, Action::Tool(tool));
                        }
                    }
                });
            });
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
        let label_text = RichText::new(label).size(16.0);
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
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let compact = ctx.content_rect().width() < chrome::COMPACT_WIDTH;
                    let cell = if compact { 61.0 } else { 79.0 };
                    for (icon, action) in [
                        ("new_file", Action::New),
                        ("open_folder", Action::Open),
                        ("save", Action::Save),
                        ("undo", Action::Undo),
                        ("redo", Action::Redo),
                        ("zoom_extents", Action::FitModel),
                    ] {
                        if matches!(action, Action::Undo | Action::FitModel) {
                            command_divider(ui);
                        }
                        if self.command_button(
                            ui,
                            icon,
                            action.label(self),
                            self.enabled(action, ctx),
                            cell,
                        ) {
                            self.run(ctx, action);
                        }
                    }
                    command_divider(ui);
                    self.tools_menu(ui, cell);
                    self.view_layout_button(ui);
                });
            });
    }

    fn command_button(
        &self,
        ui: &mut Ui,
        icon: &str,
        label: &str,
        enabled: bool,
        width: f32,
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
        response.on_hover_text(label).clicked()
    }

    fn inspector_visible(&self, ctx: &Context) -> bool {
        let default_width = if self.has_multiple_views() && cfg!(target_arch = "wasm32") {
            1160.0
        } else {
            900.0
        };
        self.inspector_open
            .unwrap_or(ctx.content_rect().width() >= default_width)
    }

    fn view_strip(&mut self, ui: &mut Ui) {
        egui::TopBottomPanel::top("views")
            .exact_height(chrome::VIEW_STRIP_HEIGHT)
            .frame(chrome::strip().fill(PANEL).inner_margin(egui::Margin {
                left: 6,
                ..egui::Margin::ZERO
            }))
            .show_inside(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                egui::ScrollArea::horizontal()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for view in self.views.clone() {
                                let label = &view.name;
                                let current = self
                                    .presentation
                                    .preview_view
                                    .as_ref()
                                    .or(self.current_view.as_ref())
                                    == Some(&view.id);
                                let font = if current {
                                    FontId::new(18.0, chrome::heading_family())
                                } else {
                                    FontId::proportional(18.0)
                                };
                                let galley = ui.painter().layout_no_wrap(label.clone(), font, INK);
                                let width = (galley.size().x + 40.0).clamp(94.0, 220.0);
                                let response = ui.add_enabled(
                                    !self.busy,
                                    egui::Button::new("")
                                        .min_size(egui::vec2(width, chrome::VIEW_STRIP_HEIGHT))
                                        .frame(false),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::selected(
                                        egui::WidgetType::SelectableLabel,
                                        response.enabled(),
                                        current,
                                        label,
                                    )
                                });
                                if current {
                                    chrome::accent(ui.painter(), response.rect);
                                } else if response.hovered() || response.has_focus() {
                                    ui.painter().rect_filled(response.rect, 0, LINE);
                                }
                                let position = response.rect.center() - 0.5 * galley.size();
                                ui.painter()
                                    .with_clip_rect(response.rect.shrink2(Vec2::new(10.0, 0.0)))
                                    .galley(position, galley, INK);
                                if response.on_hover_text(label).clicked() {
                                    self.show_scene(ui.ctx(), &view.id);
                                }
                            }
                            let action = Action::NewScene;
                            if self
                                .icon_button(
                                    ui,
                                    "plus",
                                    action.label(self),
                                    self.enabled(action, ui.ctx()),
                                )
                                .clicked()
                            {
                                self.run(ui.ctx(), action);
                            }
                        });
                    });
            });
    }

    fn keyboard(&mut self, ctx: &Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.request_document_action(ctx, DocumentAction::Close);
            }
        }
        let editing_text = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some());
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
        if editing_text || self.confirm.is_some() || self.busy {
            self.control_down = false;
            self.control_tap = false;
            return;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        let os = ctx.os();
        let action = ctx.input_mut(|input| {
            if matches!(
                self.tool,
                Tool::Tape | Tool::Move | Tool::Extrude | Tool::Scale | Tool::Bevel
            ) && !self.tools_open
            {
                let control = input.modifiers.ctrl;
                if control && !self.control_down {
                    self.control_tap = input.modifiers.matches_logically(egui::Modifiers::CTRL);
                }
                if input.events.iter().any(|event| match event {
                    egui::Event::Key {
                        pressed, modifiers, ..
                    }
                    | egui::Event::PointerButton {
                        pressed, modifiers, ..
                    } => *pressed && modifiers.ctrl,
                    _ => false,
                }) {
                    self.control_tap = false;
                }
                if !control && self.control_down && input.focused && self.control_tap {
                    if self.tool == Tool::Tape {
                        self.change_tape_mode();
                    } else if self.tool == Tool::Bevel {
                        self.bevel.step_measure();
                    } else {
                        self.alternate_mode = !self.alternate_mode;
                    }
                    self.control_tap = false;
                }
                self.control_down = control;
            }
            if matches!(self.tool, Tool::Line | Tool::Move)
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
                if self.cancel_annotation() {
                    return None;
                }
                if self.tool == Tool::Bevel {
                    self.set_tool(Tool::Select);
                    return None;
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
            self.shortcuts
                .consume(input, os, |action| action != Action::Search)
        });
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.recovery_modal() || self.extensions_modal() {
            return true;
        }
        self.units_modal()
            || self.materials_modal()
            || self.sheets_modal()
            || self.styles_modal()
            || self.import_modal()
    }
}

impl eframe::App for Workbench {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        PAPER.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        let render = _frame.wgpu_render_state();
        #[cfg(target_arch = "wasm32")]
        if let Some(initial_session) = self.initial_session.take() {
            initial_session.attach(self.client.0.clone(), ctx.clone());
        }
        self.received(ctx, render);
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
        #[cfg(debug_assertions)]
        self.tick_view_benchmark(ctx, _frame.info().cpu_usage);
        self.poll_components(ctx);
        self.poll_materials(ctx);
        self.poll_appearance(ctx);
        self.poll_sheets(ctx);
        self.poll_units(ctx);
        self.poll_imports(ctx);
        self.poll_shortcuts(ctx);
        self.capture_shortcut(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.poll_project_recovery(ctx);
            self.poll_bim(ctx);
            self.poll_terrain(ctx);
            self.poll_extensions(ctx);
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
            return;
        }
        self.keyboard(ctx);
        self.header(ctx);
        #[cfg(target_arch = "wasm32")]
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
                        ui.centered_and_justified(|ui| {
                            if self.busy {
                                ui.spinner();
                            } else {
                                #[cfg(not(target_arch = "wasm32"))]
                                if self.projects.started() {
                                    ui.horizontal(|ui| {
                                        if ui.button(self.t("New Project", "新建项目")).clicked()
                                        {
                                            self.run(ctx, Action::New);
                                        }
                                        if ui.button(self.t("Open Project…", "打开项目…")).clicked()
                                        {
                                            self.run(ctx, Action::Open);
                                        }
                                    });
                                    return;
                                }
                                if ui
                                    .button(self.t("Connect to modeling service", "连接建模服务"))
                                    .clicked()
                                {
                                    self.connect(ctx);
                                }
                            }
                        });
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
                    let pane_cursor = self.model_panes(ui, playback.as_ref(), render);
                    #[cfg(not(target_arch = "wasm32"))]
                    if matches!(pane_cursor, Some(ViewportCursor::Tool))
                        && self.confirm.is_none()
                        && !self.tools_open
                    {
                        ctx.set_cursor_icon(self.tool.cursor());
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        cursor = pane_cursor.map(|cursor| match cursor {
                            ViewportCursor::Tool => self.tool.web_cursor(
                                ctx.input(|input| input.modifiers.alt),
                                self.tape_mode.guides(),
                            ),
                            ViewportCursor::Orbit => WebCursor::Orbit,
                            ViewportCursor::Pan => WebCursor::Pan,
                            ViewportCursor::Orientation => WebCursor::Orientation,
                        });
                    }
                });
        } else {
            self.sync_gpu_panes(render, [false; 4]);
        }
        #[cfg(target_arch = "wasm32")]
        web_cursor::set(cursor.filter(|_| self.confirm.is_none() && !self.tools_open));
        self.search_commands(ctx);
        self.dialogs(ctx);
        self.poll_bevel(ctx);
        self.capture_shortcut(ctx);
        self.annotation_dialog(ctx);
        self.styles_dialog(ctx);
        self.units_dialog_ui(ctx);
        self.import_dialogs(ctx);
        self.material_dialog(ctx);
        self.delivery_dialog(ctx);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.recovery_dialog(ctx);
            self.extension_dialog(ctx);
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
                        self.save_as = false;
                        self.save(ctx);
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
    ui.add_space(11.0);
    vertical_rule(ui, 40.0);
    ui.add_space(9.0);
}
