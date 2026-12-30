use eframe::egui::Context;
use serde::Deserialize;
use serde_json::Value;
use std::sync::mpsc::Sender;

use crate::viewport::{HomeCamera, RenderScene};
use std::path::PathBuf;

#[derive(Deserialize)]
pub(crate) struct Object {
    #[serde(skip)]
    pub profile_axis: Option<[f64; 3]>,
    /// Only for independent native leaves. Transform before submitting a
    /// local edit. Never reconstruct the placement from display bounds.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub placement: Option<formo_api::Placement>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub local_height_mm: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub wall: Option<Box<crate::native::building::Wall>>,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub material: Option<String>,
    pub bounds: Option<[[f32; 3]; 2]>,
    #[serde(default)]
    pub scale: Option<[f64; 3]>,
    #[serde(default)]
    pub texture_sides: [bool; 2],
    #[serde(default)]
    pub depth: usize,
    pub layer: String,
    pub hidden: bool,
    pub locked: bool,
    pub editable: bool,
}

impl Object {
    pub(crate) fn can_extrude(&self) -> bool {
        self.editable && (self.kind == "face" || self.profile_axis.is_some())
    }
}

#[derive(Clone, Deserialize)]
pub(crate) struct OutlinerGroup {
    #[serde(skip)]
    pub definition: Option<usize>,
    /// A shared leaf that can be detached in this snapshot's open group.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub member_unique: bool,
    /// A root component whose complete hierarchy can be detached on its own.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub container_unique: bool,
    /// A shell whose direct children can become roots, including eligible shared copies.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub container_explode: bool,
    /// A private shell whose entire subtree can move into an ordinary wrapper.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub container_wrap: bool,
    /// A protected child or complete loose companion in a multi-group gesture.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub release_blocked: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub component_preview: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub nested_source: bool,
    /// World insertion pin and its displacement from the stored origin.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub component_pin: Option<Box<([f64; 3], [f64; 3])>>,
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub depth: usize,
    pub hidden: bool,
    pub locked: bool,
    pub component: bool,
    #[serde(default)]
    pub painted: bool,
    #[serde(default)]
    pub billboard: bool,
    /// Original definition, even when the picture is outside the current cut.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub picture: bool,
    #[serde(default)]
    pub solid_text: bool,
    /// A modified sign still owns a lettering record, even without an editor.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub protected_text: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub text_settings: Option<formo_api::TextSettings>,
    pub layer: String,
    pub material: Option<String>,
}

fn default_printable() -> bool {
    true
}

fn opaque_layer() -> f64 {
    1.0
}

#[derive(Clone, Deserialize)]
pub(crate) struct Layer {
    pub name: String,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default = "default_printable")]
    pub printable: bool,
    #[serde(default = "opaque_layer")]
    pub opacity: f64,
    pub visible: bool,
    pub locked: bool,
    #[serde(default)]
    pub rgba: Option<[u8; 4]>,
    #[serde(default)]
    pub custom_color: bool,
    #[serde(default)]
    pub drafting: crate::app::drafting::LayerDrafting,
}

#[cfg(not(target_arch = "wasm32"))]
impl Layer {
    /// Use document order, independent of the panel's filtering and folded folders.
    pub(crate) fn legend_rows(layers: &[Layer]) -> Vec<&Layer> {
        layers.iter().filter(|l| l.visible && l.printable).collect()
    }
}

#[derive(Clone, Deserialize)]
pub(crate) struct SavedView {
    pub id: String,
    pub name: String,
    pub camera: Option<HomeCamera>,
    #[serde(skip)]
    pub style: Option<formo_api::SceneStyle>,
    #[serde(default)]
    pub folder: Option<String>,
    #[cfg(windows)]
    #[serde(default)]
    pub photo: Option<crate::app::photo_match::PhotoInfo>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct SceneFolder {
    pub name: String,
    pub parent: Option<String>,
}

pub(crate) use formo_api::SceneAnimation;

#[derive(Deserialize)]
pub(crate) struct SavedRender {
    pub mesh: RenderScene,
    pub camera: HomeCamera,
}

#[derive(Deserialize)]
pub(crate) struct AnimationPlan {
    pub fps: u32,
    pub frames: Vec<AnimationFrame>,
}

#[derive(Deserialize)]
pub(crate) struct AnimationFrame {
    pub camera: HomeCamera,
    pub view: String,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Material {
    pub name: String,
    pub color: [u8; 4],
    #[serde(default)]
    pub texture: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct GroupSplice {
    pub triangles: [usize; 3],
    pub edges: [usize; 3],
}

#[derive(Deserialize, PartialEq)]
pub(crate) struct GroupTranslation {
    pub ids: Vec<String>,
    pub delta: [f32; 3],
}

#[derive(Deserialize)]
pub(crate) struct GroupTranslationAck {
    pub session: String,
    pub document_id: String,
    pub base_revision: String,
    pub revision: String,
    #[serde(default)]
    pub history_state: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub translation: GroupTranslation,
}

pub(crate) enum ModelReply {
    Full(Snapshot),
    Translation(GroupTranslationAck),
}

fn decode_model<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

// The click order and loose hit for each owner, without any mesh buffers.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type SelectionHits = Vec<(String, Option<crate::viewport::PlaneAnchor>)>;

// One native event binds every kind of row to the same revision and
// editing context. This evidence never crosses the file or wire boundary.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(crate) struct HistorySelection {
    pub geometry: formo_core::model::CopiedSelection,
    pub guides: Vec<usize>,
    pub dimensions: Vec<usize>,
    pub labels: Vec<usize>,
}

#[derive(Default, Deserialize)]
pub(crate) struct Snapshot {
    pub revision: Option<String>,
    pub document_id: Option<String>,
    #[serde(default)]
    pub north_deg: f64,
    #[serde(default)]
    pub history_state: u64,
    #[serde(default)]
    pub group_splices: Option<Vec<GroupSplice>>,
    #[serde(default)]
    pub placement_only: bool,
    pub session: String,
    pub name: String,
    pub objects: Option<Vec<Object>>,
    pub outliner_groups: Option<Vec<OutlinerGroup>>,
    #[serde(default)]
    pub hidden_objects_changed: bool,
    #[serde(skip)]
    pub can_unhide_last: bool,
    #[serde(skip)]
    pub can_unhide_all: bool,
    #[serde(skip)]
    pub hid_elements: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub can_revise_motion: bool,
    #[serde(skip)]
    pub preserves_parts: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub added_guides: std::ops::Range<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub copied_selection: Option<formo_core::model::CopiedSelection>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub history_selection: Option<Box<HistorySelection>>,
    // The native event detached definitions without moving any companion rows.
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub unique_selection: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub selection_hits: Option<SelectionHits>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub reference_layer_pick: Option<Vec<String>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub layer_controls_only: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub section_layer_pick: Option<u64>,
    #[serde(skip)]
    pub pane_style: Option<(usize, formo_api::SceneStyle)>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub native_watermarks: Option<Box<[formo_api::WatermarkBundle; 4]>>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub scale_figure_fallback: bool,
    #[serde(default)]
    pub curve_history: bool,
    #[serde(
        default,
        deserialize_with = "crate::viewport::shared_geometry::deserialize"
    )]
    pub mesh: Option<RenderScene>,
    pub can_undo: bool,
    pub can_redo: bool,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub pending_layer_removal: Option<(String, String)>,
    pub selected: Option<String>,
    pub selection: Vec<String>,
    pub outliner_selection: Option<Vec<String>>,
    #[serde(skip)]
    pub reveal_moved: Option<String>,
    #[serde(skip)]
    pub instance_counts: Option<(usize, usize)>,
    pub can_paste: bool,
    pub can_group: bool,
    #[serde(default)]
    pub solid_tools_available: bool,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub layer_folders: Vec<formo_api::LayerFolder>,
    #[serde(default)]
    pub drafting: crate::app::drafting::Library,
    #[serde(default)]
    pub drafting_import: Option<crate::app::drafting::ImportSummary>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    pub layer_template_import: Option<(usize, usize)>,
    pub active_layer: String,
    pub views: Vec<SavedView>,
    #[serde(default)]
    pub scene_folders: Vec<SceneFolder>,
    pub current_view: Option<String>,
    #[serde(default)]
    pub views_home: serde_json::Value,
    #[serde(default)]
    pub pane_appearance: std::collections::HashMap<usize, crate::app::appearance::PaneAppearance>,
    #[serde(default)]
    pub pane_views: std::collections::HashMap<usize, String>,
    #[serde(default)]
    pub animation: SceneAnimation,
    #[serde(default)]
    pub units: crate::app::units::UnitsSnapshot,
    #[serde(default)]
    pub annotations: crate::app::annotations::AnnotationSnapshot,
    #[serde(default)]
    pub appearance: crate::app::appearance::AppearanceSnapshot,
    #[serde(default)]
    pub sheets: Vec<crate::app::sheets::SheetSummary>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(default)]
    pub terrain: crate::app::terrain::TerrainSnapshot,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(default)]
    pub site: crate::app::site::Snapshot,
    #[serde(default)]
    pub edit_path: Vec<String>,
    #[serde(skip)]
    pub edit_instances: Option<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(default)]
    pub edit_ids: Vec<String>,
    #[serde(default)]
    pub editable_edges: Option<Vec<String>>,
    #[serde(default)]
    pub materials: Vec<Material>,
}

#[derive(Clone, Copy)]
pub(crate) enum SaveMode {
    Current,
    As,
}

impl SaveMode {
    pub(crate) fn destination(self, current: &Option<PathBuf>) -> Option<PathBuf> {
        match self {
            Self::Current => current.clone(),
            Self::As => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum AfterScope {
    None,
    Save(SaveMode),
    #[cfg(not(target_arch = "wasm32"))]
    EditSign,
}

#[derive(Clone, Copy)]
pub(crate) enum Update {
    Demo,
    Replaced,
    Opened,
    Context(AfterScope),
    OutlinerPicked,
    OutlinerHistory,
    // Local preference changes refresh a native snapshot without a model edit.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    GroupDisplay,
    Clipboard,
    Resynced,
    Selection,
    SceneShown,
    Edited {
        select_result: bool,
        line: bool,
    },
}

#[cfg(not(target_arch = "wasm32"))]
mod save_guard;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use save_guard::{SourceFile, lease};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    len: u64,
    digest: [u8; 32],
}

pub(crate) enum Event {
    Snapshot(u64, Result<ModelReply, String>, Update),
    Picked(Result<Option<PickedFile>, String>),
    Downloaded(u64, Result<Vec<u8>, String>, Option<PathBuf>),
    #[cfg(any(target_arch = "wasm32", test))]
    DownloadRequested(u64, PathBuf),
    Saved(u64, Result<Option<PathBuf>, String>, Option<FileStamp>),
    #[cfg(not(target_arch = "wasm32"))]
    SaveBackupWarning(u64, String),
    #[cfg(not(target_arch = "wasm32"))]
    SaveNameWarning(u64, String),
}

/// Both halves of a save carry the same modeling request identity.
pub(crate) struct SaveReply {
    pub sequence: u64,
    pub tx: Sender<Event>,
    pub ctx: Context,
}

pub(crate) struct PickedFile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub path: Option<PathBuf>,
}

pub(crate) struct Request {
    url: String,
    body: Option<(&'static str, Vec<u8>)>,
    #[cfg(target_arch = "wasm32")]
    start_in_frame: bool,
    #[cfg(not(target_arch = "wasm32"))]
    delete: bool,
}

impl Request {
    pub(crate) fn get(url: String) -> Self {
        Self {
            url,
            body: None,
            #[cfg(target_arch = "wasm32")]
            start_in_frame: false,
            #[cfg(not(target_arch = "wasm32"))]
            delete: false,
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn delete(url: String) -> Self {
        Self {
            delete: true,
            ..Self::get(url)
        }
    }

    pub(crate) fn with_bytes(url: String, mime: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            body: Some((mime, bytes)),
            ..Self::get(url)
        }
    }

    pub fn upload(url: String, bytes: Vec<u8>) -> Self {
        Self::with_bytes(url, "application/octet-stream", bytes)
    }
}

pub(crate) fn json_request(url: String, body: Value) -> Request {
    Request::with_bytes(url, "application/json", body.to_string().into_bytes())
}

pub(crate) fn initial_session_request(endpoint: &str) -> Request {
    json_request(format!("{endpoint}/api/session"), serde_json::json!({}))
}

type SnapshotResponse = Result<(u16, bool, Vec<u8>), String>;

#[cfg(target_arch = "wasm32")]
pub(crate) struct InitialSession {
    // The network can finish during WebGPU setup without decoding geometry yet.
    reply: Option<futures_channel::oneshot::Receiver<SnapshotResponse>>,
    sequence: u64,
    owns_session: bool,
}

#[cfg(target_arch = "wasm32")]
impl InitialSession {
    pub(crate) fn prepare(resume: Option<String>) -> (ModelingApi, Self, impl FnOnce() + Send) {
        let (tx, reply) = futures_channel::oneshot::channel();
        let mut modeling = ModelingApi::default();
        let sequence = modeling.next_request();
        let owns_session = resume.is_none();
        let request = resume.map_or_else(|| initial_session_request(""), |session| {
            Request::get(format!("/api/session/{}", urlencoding::encode(&session)))
        });
        let start = move || {
            fetch_response(request, move |response| {
                if let Err(response) = tx.send(response) && owns_session {
                    Self::receive(sequence, response, true, Self::close_unused);
                }
            });
        };
        (
            modeling,
            Self {
                reply: Some(reply),
                sequence,
                owns_session,
            },
            start,
        )
    }

    pub(crate) fn attach(mut self, tx: Sender<Event>, ctx: Context) {
        let mut reply = self.reply.take().expect("initial session already attached");
        let sequence = self.sequence;
        let owns_session = self.owns_session;
        let complete = move |response| {
            Self::receive(sequence, response, owns_session, move |event| match tx.send(event) {
                Ok(()) => ctx.request_repaint(),
                Err(error) if owns_session => Self::close_unused(error.0),
                Err(_) => {},
            });
        };
        match reply.try_recv() {
            Ok(Some(response)) => complete(response),
            Ok(None) => ehttp::spawn_future(async move {
                if let Ok(response) = reply.await {
                    complete(response);
                }
            }),
            Err(_) => {}
        }
    }

    fn receive(
        sequence: u64,
        response: SnapshotResponse,
        demo: bool,
        complete: impl FnOnce(Event) + Send + 'static,
    ) {
        let update = if demo { Update::Demo } else { Update::Replaced };
        ModelingApi::complete_snapshot(sequence, update, None, response, complete);
    }

    fn close_unused(event: Event) {
        let Event::Snapshot(_, Ok(ModelReply::Full(snapshot)), _) = event else {
            return;
        };
        // Creating a session is a server-side write even if the WebGPU startup failed.
        let mut request = ehttp::Request::get(format!(
            "/api/session/{}",
            urlencoding::encode(&snapshot.session)
        ));
        request.method = "DELETE".into();
        ehttp::fetch(request, |_| {});
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for InitialSession {
    fn drop(&mut self) {
        if self.owns_session && let Some(reply) = &mut self.reply
            && let Ok(Some(response)) = reply.try_recv()
        {
            Self::receive(self.sequence, response, self.owns_session, Self::close_unused);
        }
    }
}

#[derive(Default)]
pub(crate) struct ModelingApi {
    sequence: u64,
    pending_group_move: Option<GroupTranslation>,
    revision: Option<String>,
    document_id: Option<String>,
}

impl ModelingApi {
    pub fn document_id(&self) -> Option<&str> {
        self.document_id.as_deref()
    }

    pub fn revision(&self) -> Option<&str> {
        self.revision.as_deref()
    }

    pub(crate) fn current_request(&self) -> u64 {
        self.sequence
    }

    pub fn accepts(&self, sequence: u64) -> bool {
        self.sequence == sequence
    }

    pub fn same_document(&self, document_id: &Option<String>) -> bool {
        document_id.is_some() && self.document_id == *document_id
    }

    pub fn accepts_translation(&self, ack: &GroupTranslationAck) -> bool {
        self.pending_group_move.as_ref() == Some(&ack.translation)
            && self.document_id.as_deref() == Some(&ack.document_id)
            && self.revision.as_deref() == Some(&ack.base_revision)
            && !ack.revision.is_empty()
            && ack.revision != ack.base_revision
    }

    pub fn applied(&mut self, revision: Option<String>, document_id: Option<String>) -> bool {
        // A snapshot from import also supersedes any earlier modeling reply.
        self.sequence += 1;
        self.pending_group_move = None;
        self.revision = revision;
        let changed = self.document_id != document_id;
        self.document_id = document_id;
        changed
    }

    pub fn command(
        &mut self,
        session_url: String,
        body: Value,
        update: Update,
        tx: Sender<Event>,
        ctx: Context,
    ) {
        let mut url = format!("{session_url}/command");
        if let Some(base) = &self.revision {
            url.push_str("?base=");
            url.push_str(&urlencoding::encode(base));
        }
        self.pending_group_move = if body["op"] == "move"
            && body["copy"] != true
            && body["ids"].as_array().is_some_and(|ids| ids.len() > 1)
        {
            GroupTranslation::deserialize(&body).ok()
        } else {
            None
        };
        let request = json_request(url, body);
        #[cfg(target_arch = "wasm32")]
        let request = Request {
            // Only copy small modeling commands into the browser during a UI frame.
            start_in_frame: request
                .body
                .as_ref()
                .is_some_and(|(_, bytes)| bytes.len() <= 4096),
            ..request
        };
        self.send_snapshot(request, update, Some(session_url), move |event| {
            deliver(&tx, &ctx, event);
        });
    }

    pub fn snapshot(&mut self, request: Request, update: Update, tx: Sender<Event>, ctx: Context) {
        self.pending_group_move = None;
        self.send_snapshot(request, update, None, move |event| {
            deliver(&tx, &ctx, event);
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn native_snapshot(
        &mut self,
        host: crate::native::Projects,
        job: crate::native::Job,
        copies: Option<(Option<String>, usize)>,
        slot: usize,
        update: Update,
        tx: Sender<Event>,
        ctx: Context,
    ) -> u64 {
        self.pending_group_move = None;
        let seq = self.next_request();
        std::thread::spawn(move || {
            let result = host.run(job).map(|mut snapshot| {
                // Resolve copy history on the document worker. The revision
                // check also excludes a competing edit after the snapshot.
                if let Some((first, count)) = copies
                    && let Some(base) = snapshot.revision.as_deref()
                {
                    snapshot.copied_selection = host.copied_selection(
                        &snapshot.session,
                        base,
                        first.as_deref().unwrap_or(base),
                        count,
                    );
                }
                // A pane change while the document worker runs cannot
                // redirect the requested camera to another viewport.
                if let Some(id) = snapshot.current_view.take() {
                    snapshot.pane_views.insert(slot, id);
                }
                ModelReply::Full(snapshot)
            });
            deliver(&tx, &ctx, Event::Snapshot(seq, result, update));
        });
        seq
    }

    pub(crate) fn next_request(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn send_snapshot(
        &mut self,
        request: Request,
        update: Update,
        recovery: Option<String>,
        complete: impl FnOnce(Event) + Send + 'static,
    ) {
        let sequence = self.next_request();
        fetch_response(request, move |response| {
            Self::complete_snapshot(sequence, update, recovery, response, complete);
        });
    }

    fn complete_snapshot(
        sequence: u64,
        update: Update,
        recovery: Option<String>,
        response: SnapshotResponse,
        complete: impl FnOnce(Event) + Send + 'static,
    ) {
        #[derive(Deserialize)]
        struct Conflict {
            current: Snapshot,
        }
        let (result, update, uncertain) = match response {
            Ok((409, _, bytes)) => (
                serde_json::from_slice::<Conflict>(&bytes)
                    .map(|reply| ModelReply::Full(reply.current))
                    .map_err(|e| e.to_string()),
                Update::Resynced,
                true,
            ),
            Ok((status, translation, bytes)) if (200..300).contains(&status) => (
                if translation {
                    decode_model(&bytes).map(ModelReply::Translation)
                } else {
                    decode_model(&bytes).map(ModelReply::Full)
                },
                update,
                true,
            ),
            Ok((status, _, bytes)) => (Err(checked_error(status, &bytes)), update, status >= 500),
            Err(error) => (Err(error), update, true),
        };
        // A lost ACK may follow a committed edit. Read once, never replay it.
        if uncertain
            && result.is_err()
            && let Some(url) = recovery
        {
            fetch(Request::get(url), move |reply| {
                let restored = reply
                    .and_then(|bytes| decode_model(&bytes))
                    .map(ModelReply::Full);
                complete(Event::Snapshot(sequence, restored, Update::Resynced));
            });
        } else {
            complete(Event::Snapshot(sequence, result, update));
        }
    }
}

pub(crate) fn download(url: String, path: Option<PathBuf>, reply: SaveReply) {
    fetch(Request::get(url), move |response| {
        deliver(&reply.tx, &reply.ctx, Event::Downloaded(reply.sequence, response, path));
    });
}

pub(crate) const DOCUMENT_EXTENSION: &str = "fm";
pub(crate) const DOCUMENT_EXTENSIONS: &[&str] = &[DOCUMENT_EXTENSION, "igz"];

pub(crate) fn document_stem(name: &str) -> &str {
    name.rsplit_once('.')
        .filter(|(_, extension)| {
            DOCUMENT_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(extension))
        })
        .map_or(name, |(stem, _)| stem)
}

pub(crate) fn model_byte_limit(native: bool) -> Option<u32> {
    #[cfg(not(target_arch = "wasm32"))]
    if native {
        return Some(formo_core::model::MAX_NATIVE_FILE_BYTES as u32);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = native;
    None
}

pub(crate) fn pick_file(native: bool, tx: Sender<Event>, ctx: Context) {
    pick_assets("FORMO model", DOCUMENT_EXTENSIONS, false, model_byte_limit(native), move |result| {
        deliver(&tx, &ctx, Event::Picked(result.map(|mut files| files.pop())));
    });
}

pub(crate) fn pick_bytes(
    label: &'static str,
    extensions: &'static [&'static str],
    receive: impl FnOnce(Result<Option<PickedFile>, String>) + Send + 'static,
) {
    pick_assets(label, extensions, false, None, move |result| {
        receive(result.map(|files| files.into_iter().next()));
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_assets(
    label: &'static str,
    extensions: &'static [&'static str],
    multiple: bool,
    byte_limit: Option<u32>,
    receive: impl FnOnce(Result<Vec<PickedFile>, String>) + Send + 'static,
) {
    dispatch(async move {
        let Some(dialog) = desktop_file_dialog() else {
            return receive(Ok(Vec::new()));
        };
        let dialog = dialog.add_filter(label, extensions);
        let files = if multiple {
            dialog.pick_files().await.unwrap_or_default()
        } else {
            dialog.pick_file().await.into_iter().collect()
        };
        let mut bytes_left = byte_limit.map(u64::from).unwrap_or(u64::MAX);
        receive(
            files
                .into_iter()
                .map(|file| {
                    let path = file.path().to_owned();
                    remember_directory(&path);
                    read_asset(path, &mut bytes_left)
                })
                .collect(),
        );
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_blender_path(receive: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    dispatch(async move {
        let Some(mut dialog) = desktop_file_dialog() else {
            return receive(None);
        };
        if cfg!(windows) {
            dialog = dialog.add_filter("Blender executable", &["exe"]);
        }
        receive(dialog.pick_file().await.map(|file| file.path().to_owned()));
    });
}

#[cfg(not(target_arch = "wasm32"))]
static FILE_DIRECTORY: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn use_document_directory(path: Option<&std::path::Path>) {
    if let Some(parent) = path.and_then(std::path::Path::parent) {
        FILE_DIRECTORY
            .lock()
            .unwrap()
            .get_or_insert_with(|| parent.to_owned());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn remember_directory(path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        *FILE_DIRECTORY.lock().unwrap() = Some(parent.to_owned());
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn system_file_dialog() -> Option<rfd::AsyncFileDialog> {
    // A missing injected path in a passive replay is a cancellation. The
    // application's focus guard cannot control a separate OS file chooser.
    if cfg!(test) || (cfg!(feature = "qa-benchmark")
        && std::env::var_os("FORMO_QA_BACKGROUND").is_some())
    {
        return None;
    }
    Some(rfd::AsyncFileDialog::new())
}

#[cfg(not(target_arch = "wasm32"))]
fn desktop_file_dialog() -> Option<rfd::AsyncFileDialog> {
    let dialog = system_file_dialog()?;
    Some(if let Some(directory) = FILE_DIRECTORY.lock().unwrap().as_ref() {
        dialog.set_directory(directory)
    } else {
        dialog
    })
}

pub(crate) fn read_dropped_assets(
    files: Vec<eframe::egui::DroppedFile>,
    byte_limit: Option<u32>,
    receive: impl FnOnce(Result<Vec<PickedFile>, String>) + Send + 'static,
) {
    dispatch(async move {
        let mut remaining = byte_limit.map(u64::from).unwrap_or(u64::MAX);
        receive(
            files
                .into_iter()
                .map(|file| {
                    if let Some(bytes) = file.bytes {
                        remaining = remaining
                            .checked_sub(bytes.len() as u64)
                            .ok_or("Files exceed the import size limit.")?;
                        return Ok(PickedFile {
                            name: file.name,
                            path: file.path,
                            bytes: bytes.to_vec(),
                        });
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(path) = file.path {
                        remember_directory(&path);
                        return read_asset(path, &mut remaining);
                    }
                    Err(format!("Could not read {}.", file.name))
                })
                .collect(),
        );
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_project(path: PathBuf, native: bool, tx: Sender<Event>, ctx: Context) {
    dispatch(async move {
        let mut limit = model_byte_limit(native).map(u64::from).unwrap_or(u64::MAX);
        deliver(&tx, &ctx, Event::Picked(read_asset(path, &mut limit).map(Some)));
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn read_asset(path: PathBuf, remaining: &mut u64) -> Result<PickedFile, String> {
    use std::io::Read;
    let read_error = |error| format!("{}: {error}", path.display());
    let bytes = if *remaining == u64::MAX {
        std::fs::read(&path).map_err(read_error)?
    } else {
        let limit_error = || format!("{} · 文件超过剩余读取上限 {} 字节", path.display(), remaining);
        let file = std::fs::File::open(&path).map_err(read_error)?;
        if file.metadata().map_err(read_error)?.len() > *remaining {
            return Err(limit_error());
        }
        // A file may grow between opening it and reading the last chunk.
        let mut bytes = Vec::new();
        file.take(*remaining + 1).read_to_end(&mut bytes).map_err(read_error)?;
        *remaining = remaining.checked_sub(bytes.len() as u64).ok_or_else(limit_error)?;
        bytes
    };
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    Ok(PickedFile {
        name,
        bytes,
        path: Some(path),
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn pick_assets(
    _label: &'static str,
    extensions: &'static [&'static str],
    multiple: bool,
    byte_limit: Option<u32>,
    receive: impl FnOnce(Result<Vec<PickedFile>, String>) + Send + 'static,
) {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
    export function pickFormoFiles(accept, multiple, limit) {
        return new Promise((resolve, reject) => {
            const input = document.createElement("input");
            input.type = "file";
            input.accept = accept;
            input.multiple = multiple;
            input.hidden = true;
            input.addEventListener("cancel", () => { input.remove(); resolve([]); }, {once: true});
            input.addEventListener("change", async () => {
                const files = Array.from(input.files);
                input.remove();
                try {
                    if (limit && files.reduce((size, file) => size + file.size, 0) > limit) {
                        throw new Error("The selected files exceed the import size limit.");
                    }
                    const selected = [];
                    for (const file of files) {
                        selected.push([file.webkitRelativePath || file.name,
                                       new Uint8Array(await file.arrayBuffer())]);
                    }
                    resolve(selected);
                } catch (error) {
                    reject(error);
                }
            }, {once: true});
            document.body.append(input);
            try { input.showPicker(); }
            catch (error) { input.remove(); reject(error); }
        });
    }
    "#)]
    extern "C" {
        #[wasm_bindgen(catch, js_name = pickFormoFiles)]
        async fn pick_from_browser(
            accept: &str,
            multiple: bool,
            limit: u32,
        ) -> Result<JsValue, JsValue>;
    }

    dispatch(async move {
        let accept = extensions
            .iter()
            .map(|extension| format!(".{extension}"))
            .collect::<Vec<_>>()
            .join(",");
        let result = pick_from_browser(&accept, multiple, byte_limit.unwrap_or(0))
            .await
            .map_err(|e| {
                e.as_string()
                    .or_else(|| e.dyn_ref::<js_sys::Error>().map(|err| err.message().into()))
                    .unwrap_or_else(|| "Could not open the browser file picker.".to_owned())
            })
            .map(|files| {
                js_sys::Array::from(&files)
                    .iter()
                    .map(|file| {
                        let parts = js_sys::Array::from(&file);
                        PickedFile {
                            name: parts.get(0).as_string().unwrap_or_default(),
                            bytes: js_sys::Uint8Array::new(&parts.get(1)).to_vec(),
                            path: None,
                        }
                    })
                    .collect()
            });
        receive(result);
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_file(
    name: String,
    path: Option<PathBuf>,
    bytes: Vec<u8>,
    open_paths: Vec<PathBuf>,
    previous_backup: bool,
    saved_url: Option<String>,
    source: Option<SourceFile>,
    SaveReply { sequence, tx, ctx }: SaveReply,
) {
    save_desktop_artifact(
        name,
        path,
        "FORMO model",
        DOCUMENT_EXTENSION,
        bytes,
        open_paths,
        previous_backup,
        source,
        move |result, stamp| {
            let warning = result.as_ref().ok().and_then(|saved| saved.as_ref())
                .and_then(|(_, warning)| warning.clone());
            let result = result.map(|saved| saved.map(|(path, _)| path));
            let name = result.as_ref().ok().and_then(Option::as_ref)
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned());
            let finish = move |error: Option<String>| {
                deliver(&tx, &ctx, Event::Saved(sequence, result, stamp));
                if let Some(warning) = warning {
                    deliver(&tx, &ctx, Event::SaveBackupWarning(sequence, warning));
                }
                if let Some(error) = error {
                    deliver(&tx, &ctx, Event::SaveNameWarning(sequence, error));
                }
            };
            // Publish the basename only after the atomic write. Keep the UI busy
            // until exports and MCP can observe the new name.
            if let (Some(url), Some(name)) = (saved_url, name) {
                let request = json_request(url, serde_json::json!({"name": name}));
                fetch(request, move |reply| finish(reply.err()));
            } else {
                finish(None);
            }
        },
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_local_path(
    title: &'static str,
    label: &'static str,
    extensions: &'static [&'static str],
    receive: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    dispatch(async move {
        let Some(dialog) = desktop_file_dialog() else {
            return receive(None);
        };
        let selected = dialog.set_title(title).add_filter(label, extensions)
            .pick_file().await.map(|file| file.path().to_owned());
        receive(selected);
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_artifact(
    name: String,
    path: Option<PathBuf>,
    label: &'static str,
    extension: &'static str,
    bytes: Vec<u8>,
    open_paths: Vec<PathBuf>,
    receive: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    save_desktop_artifact(name, path, label, extension, bytes, open_paths, false, None,
        move |result, _| receive(result.map(|saved| saved.map(|(path, _)| path))));
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct LayerTemplateExport {
    target: PathBuf,
    temp: tempfile::NamedTempFile,
}

#[cfg(not(target_arch = "wasm32"))]
impl LayerTemplateExport {
    fn check_target(target: &std::path::Path, protected: &[PathBuf]) -> std::io::Result<()> {
        use std::io::{Error, ErrorKind};
        if protected.iter().any(|open| same_file(target, open)) {
            return Err(Error::new(ErrorKind::PermissionDenied, "Open project path."));
        }
        // Also reject dangling links. persist_noclobber closes the race with
        // another writer after these early checks.
        match std::fs::symlink_metadata(target) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
            Ok(_) => Err(Error::new(ErrorKind::AlreadyExists, "File exists.")),
        }
    }

    fn stage(mut path: PathBuf, text: &str, protected: &[PathBuf]) -> std::io::Result<Self> {
        use std::io::{Error, ErrorKind, Write};
        if text.is_empty() || text.len() > formo_api::MAX_LAYER_TEMPLATE_BYTES {
            return Err(Error::new(ErrorKind::InvalidData, "Invalid template size."));
        }
        if path.extension().is_none() {
            path.set_extension("json");
        }
        if path.file_name().is_some_and(|name| name.to_string_lossy().contains(':'))
            || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
            return Err(Error::new(ErrorKind::InvalidInput, "Choose a .json destination."));
        }
        Self::check_target(&path, protected)?;
        let temp = stage_model(&path, |file| file.write_all(text.as_bytes()))?;
        Ok(Self { target: path, temp })
    }

    /// Publish only after the workbench rechecks the request binding.
    pub(crate) fn publish(self, protected: &[PathBuf]) -> std::io::Result<()> {
        Self::check_target(&self.target, protected)?;
        #[cfg(windows)]
        let _lease = lease(&self.target)?;
        self.temp.persist_noclobber(&self.target).map_err(|err| err.error)?;
        #[cfg(not(any(test, feature = "qa-benchmark")))]
        remember_directory(&self.target);
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn stage_layer_template(
    title: &'static str,
    path: Option<PathBuf>,
    text: String,
    protected: Vec<PathBuf>,
    receive: impl FnOnce(std::io::Result<Option<LayerTemplateExport>>) + Send + 'static,
) {
    dispatch(async move {
        let path = match path {
            Some(path) => Some(path),
            #[cfg(any(test, feature = "qa-benchmark"))]
            None => {
                let _ = title;
                None
            }
            #[cfg(not(any(test, feature = "qa-benchmark")))]
            None => match desktop_file_dialog() {
                Some(dialog) => dialog
                    .set_title(title)
                    .set_file_name("layers.json")
                    .add_filter("JSON", &["json"])
                    .save_file().await.map(|file| file.path().to_owned()),
                None => None,
            },
        };
        receive(path.map(|path| LayerTemplateExport::stage(path, &text, &protected)).transpose());
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_patterns(
    kind: &'static str,
    path: Option<PathBuf>,
    text: String,
    open_paths: Vec<PathBuf>,
    receive: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    save_desktop_artifact(
        format!("FORMO.{kind}"),
        path,
        if kind == "lin" {
            "LIN line types"
        } else {
            "PAT hatch patterns"
        },
        kind,
        text.into_bytes(),
        open_paths,
        false,
        None,
        move |result, _| receive(result.map(|saved| saved.map(|(path, _)| path))),
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn save_desktop_artifact(
    name: String,
    path: Option<PathBuf>,
    label: &'static str,
    extension: &'static str,
    bytes: Vec<u8>,
    open_paths: Vec<PathBuf>,
    previous_backup: bool,
    source: Option<SourceFile>,
    receive: impl FnOnce(Result<Option<(PathBuf, Option<String>)>, String>, Option<FileStamp>) + Send + 'static,
) {
    dispatch(async move {
        let from_dialog = path.is_none();
        let path = match path {
            Some(path) => Some(path),
            None => match desktop_file_dialog() {
                Some(dialog) => dialog
                    .add_filter(label, &[extension])
                    .set_file_name(name)
                    .save_file()
                    .await
                    .map(|file| file.path().to_owned()),
                None => None,
            },
        };
        let result = path
            .map(|path| {
                let export = extension != DOCUMENT_EXTENSION;
                // A path from the current document is already the exact target,
                // including when the user opened a file with no extension.
                let result = write_artifact(path, (from_dialog || export).then_some(extension), &bytes,
                                            &open_paths, previous_backup, source.as_ref());
                if from_dialog && let Ok((path, _)) = &result {
                    remember_directory(path);
                }
                result
            })
            .transpose()
            .map_err(|error| error.to_string());
        let stamp = (extension == DOCUMENT_EXTENSION && matches!(result, Ok(Some(_))))
            .then(|| FileStamp::of(&bytes));
        receive(result, stamp);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn write_artifact(
    mut path: PathBuf,
    dialog_extension: Option<&str>,
    bytes: &[u8],
    open_paths: &[PathBuf],
    previous_backup: bool,
    source: Option<&SourceFile>,
) -> std::io::Result<(PathBuf, Option<String>)> {
    // A dialog filter alone does not enforce the suffix. Never retarget a
    // supplied suffix or accept a backup as a Save As destination.
    let inferred = path.extension().is_none() && dialog_extension.is_some();
    if let Some(extension) = dialog_extension {
        if let Some(actual) = path.extension() {
            let valid = if extension == DOCUMENT_EXTENSION {
                DOCUMENT_EXTENSIONS.iter().any(|ext| actual.eq_ignore_ascii_case(*ext))
            } else {
                actual.eq_ignore_ascii_case(extension)
            };
            if !valid {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,
                    format!("Choose a file with the .{extension} extension.")));
            }
        } else if !path.set_extension(extension) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "Missing file name."));
        }
    }
    if open_paths.iter().any(|open| same_file(&path, open)) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "{} is already open in another project. Choose a different file.",
                path.display()
            ),
        ));
    }
    use std::io::Write;
    let temp = stage_model(&path, |temp| temp.write_all(bytes))?;
    // Save As and exports can target a live recovery archive even without
    // a source stamp. Respect its lease before writing the backup. Windows
    // also needs the lease through the close-before-replace interval for
    // every target. On Unix avoid persistent lock files for other exports.
    let _lease = if cfg!(windows)
        || path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("igz"))
    {
        Some(lease(&path)?)
    } else {
        None
    };
    if inferred {
        // No overwrite prompt covered the inferred name. Create only, even
        // if a different writer publishes it while this save is staged.
        temp.persist_noclobber(&path).map_err(|err| {
            if err.error.kind() == std::io::ErrorKind::AlreadyExists {
                std::io::Error::new(std::io::ErrorKind::AlreadyExists,
                    format!("{} already exists. Choose the full file name to replace it.", path.display()))
            } else {
                err.error
            }
        })?;
        return Ok((path, None));
    }
    let current = save_guard::current(source, &path)?;
    // Keep both leases through publication. Stage the old bytes now, but
    // leave the prior backup untouched until the main replacement succeeds.
    #[cfg(windows)]
    let _backup_lease;
    let pending_backup = if previous_backup && path.is_file() {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".bak");
        let backup = path.with_file_name(name);
        #[cfg(windows)]
        {
            _backup_lease = lease(&backup)?;
        }
        let staged = stage_backup(&path, &backup, current.as_ref().map(|h| h.as_file()));
        // Check after the potentially long copy. A conflicting binding is
        // fatal, unlike an ordinary failed copy.
        save_guard::check_backup(&backup, open_paths, source)?;
        Some((backup, staged))
    } else {
        None
    };
    if let Some(handle) = &current {
        save_guard::check_path(handle, &path)?;
    }
    #[cfg(windows)]
    drop(current);
    temp.persist(&path)?;
    let warning = pending_backup.and_then(|(backup, staged)| {
        staged.and_then(|temp| temp.persist(backup).map_err(Into::into))
            .err().map(|error| error.to_string())
    });
    Ok((path, warning))
}

#[cfg(not(target_arch = "wasm32"))]
fn stage_backup(
    path: &std::path::Path,
    backup: &std::path::Path,
    current: Option<&std::fs::File>,
) -> std::io::Result<tempfile::NamedTempFile> {
    let file;
    let mut source = if let Some(current) = current {
        current
    } else {
        file = std::fs::File::open(path)?;
        &file
    };
    stage_model(backup, |temp| std::io::copy(&mut source, temp).map(|_| ()))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || same_file::is_same_file(a, b).unwrap_or(false)
        || std::fs::canonicalize(a)
            .ok()
            .zip(std::fs::canonicalize(b).ok())
            .is_some_and(|(a, b)| a == b)
}

/// Use the same stale-file guard as project saves. For a never-saved
/// preference file there is no prior stamp, so only creation is allowed.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_settings_if_current(
    path: &std::path::Path,
    bytes: &[u8],
    stamp: Option<FileStamp>,
) -> std::io::Result<()> {
    use std::io::Write;
    if stamp.is_some() {
        let source = SourceFile {
            path: path.into(),
            stamp,
        };
        write_artifact(path.into(), None, bytes, &[], false, Some(&source))?;
    } else {
        stage_model(path, |file| file.write_all(bytes))?.persist_noclobber(path)?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_model(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    atomic_model_write(path, |temp| temp.write_all(bytes))
}

#[cfg(not(target_arch = "wasm32"))]
fn atomic_model_write(path: &std::path::Path, write: impl FnOnce(&mut tempfile::NamedTempFile) -> std::io::Result<()>) -> std::io::Result<()> {
    stage_model(path, write)?.persist(path)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn stage_model(
    path: &std::path::Path,
    write: impl FnOnce(&mut tempfile::NamedTempFile) -> std::io::Result<()>,
) -> std::io::Result<tempfile::NamedTempFile> {
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    write(&mut temp)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

#[cfg(any(target_arch = "wasm32", test))]
impl SaveReply {
    pub(crate) fn browser_download(self, result: Result<Option<PathBuf>, String>) {
        // An anchor click cannot tell us whether the browser completed,
        // cancelled or blocked the download. Only a user can confirm it.
        let event = match result {
            Ok(Some(name)) => Event::DownloadRequested(self.sequence, name),
            other => Event::Saved(self.sequence, other, None),
        };
        deliver(&self.tx, &self.ctx, event);
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_file(
    name: String,
    _path: Option<PathBuf>,
    bytes: Vec<u8>,
    reply: SaveReply,
) {
    save_artifact(
        name,
        _path,
        "FORMO model",
        DOCUMENT_EXTENSION,
        bytes,
        Vec::new(),
        move |result| reply.browser_download(result),
    );
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_artifact(
    name: String,
    _path: Option<PathBuf>,
    _label: &'static str,
    _extension: &'static str,
    bytes: Vec<u8>,
    _open_paths: Vec<PathBuf>,
    receive: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use web_sys::{Blob, HtmlAnchorElement, Url};

    let download = || -> Result<(), JsValue> {
        let window =
            web_sys::window().ok_or_else(|| JsValue::from_str("Browser window unavailable"))?;
        let document = window
            .document()
            .ok_or_else(|| JsValue::from_str("Browser document unavailable"))?;
        let body = document
            .body()
            .ok_or_else(|| JsValue::from_str("Browser document not ready"))?;
        let anchor: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes.as_slice()));
        let url = Url::create_object_url_with_blob(&Blob::new_with_u8_array_sequence(&parts)?)?;
        anchor.set_href(&url);
        anchor.set_download(&name);
        body.append_child(&anchor)?;
        anchor.click();
        anchor.remove();
        let release = Closure::once_into_js(move || {
            let _ = Url::revoke_object_url(&url);
        });
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(release.unchecked_ref(), 1000)?;
        Ok(())
    };
    let result = download().map(|()| Some(PathBuf::from(name))).map_err(|e| {
        e.as_string()
            .unwrap_or_else(|| "The browser could not download the file.".to_owned())
    });
    receive(result);
}

#[cfg(target_arch = "wasm32")]
fn fetch_response(
    request: Request,
    callback: impl FnOnce(Result<(u16, bool, Vec<u8>), String>) + Send + 'static,
) {
    let start_in_frame = request.start_in_frame;
    let mut request = if let Some((mime, body)) = request.body {
        let mut post = ehttp::Request::post(request.url, body);
        post.headers.insert("Content-Type", mime);
        post
    } else {
        ehttp::Request::get(request.url)
    };
    request.headers.insert("X-Formo-Sync", "3");
    request
        .headers
        .insert("X-Formo-Geometry", crate::viewport::shared_geometry::FORMAT);
    request.headers.insert("X-Formo-Client", "web");
    let done = move |result: ehttp::Result<ehttp::Response>| {
        callback(result.map(|res| {
            let translation = res.headers.get("x-formo-translation") == Some("1");
            (res.status, translation, res.bytes)
        }));
    };
    if !start_in_frame {
        ehttp::fetch(request, done);
        return;
    }

    // Start window.fetch before the remainder of this frame's 3D work.
    // The queued task owns the response, including any immediate setup error.
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};
    let mut fetch = Box::pin(ehttp::fetch_async(request));
    let first = fetch
        .as_mut()
        .poll(&mut TaskContext::from_waker(Waker::noop()));
    ehttp::spawn_future(async move {
        let response = match first {
            Poll::Ready(result) => result,
            Poll::Pending => fetch.await,
        };
        done(response);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_response(
    request: Request,
    callback: impl FnOnce(Result<(u16, bool, Vec<u8>), String>) + Send + 'static,
) {
    use std::io::Read;
    use std::time::Duration;

    std::thread::spawn(move || {
        let read = || -> Result<(u16, bool, Vec<u8>), String> {
            if request.url.starts_with("native:") {
                return Err("此操作尚未接入独立桌面版。".into());
            }
            let agent = ureq::AgentBuilder::new()
                .redirects(0)
                .timeout_connect(Duration::from_secs(5))
                .timeout_read(Duration::from_secs(60))
                .build();
            let reply = if request.delete {
                agent
                    .delete(&request.url)
                    .set("X-Formo-Client", "desktop")
                    .set("X-Formo-Sync", "3")
                    .call()
            } else if let Some((mime, body)) = request.body {
                agent
                    .post(&request.url)
                    .set("X-Formo-Client", "desktop")
                    .set("X-Formo-Sync", "3")
                    .set("X-Formo-Geometry", crate::viewport::shared_geometry::FORMAT)
                    .set("Content-Type", mime)
                    .send_bytes(&body)
            } else {
                agent
                    .get(&request.url)
                    .set("X-Formo-Client", "desktop")
                    .set("X-Formo-Sync", "3")
                    .set("X-Formo-Geometry", crate::viewport::shared_geometry::FORMAT)
                    .call()
            };
            let response = match reply {
                Ok(response) | Err(ureq::Error::Status(_, response)) => response,
                Err(error) => return Err(error.to_string()),
            };
            let status = response.status();
            let translation = response.header("X-Formo-Translation") == Some("1");
            let mut bytes = Vec::new();
            response
                .into_reader()
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            Ok((status, translation, bytes))
        };
        callback(read());
    });
}

pub(crate) fn fetch(
    request: Request,
    callback: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static,
) {
    fetch_response(request, move |result| {
        callback(result.and_then(|(status, _, bytes)| checked_response(status, bytes)));
    });
}

fn checked_response(status: u16, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if (200..300).contains(&status) {
        return Ok(bytes);
    }
    Err(checked_error(status, &bytes))
}

fn checked_error(status: u16, bytes: &[u8]) -> String {
    serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|body| body["error"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("HTTP {status}"))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #[test]
    fn native_project_reads_are_bounded_before_parsing() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/model/measured.fm");
        let n = path.metadata().unwrap().len();
        let mut remaining = n - 1;
        assert!(super::read_asset(path.clone(), &mut remaining).is_err());
        assert_eq!(remaining, n - 1);
        remaining = n;
        assert_eq!(super::read_asset(path, &mut remaining).unwrap().bytes.len() as u64, n);
        assert_eq!(remaining, 0);
        assert_eq!(super::model_byte_limit(true), Some(64 * 1024 * 1024));
        assert_eq!(super::model_byte_limit(false), None);
    }

    use super::*;

    #[test]
    fn layer_template_no_system_dialog_in_passive_tests() {
        assert!(system_file_dialog().is_none());
        assert!(desktop_file_dialog().is_none());
    }

    #[test]
    fn layer_template_export_never_replaces_a_file_or_an_open_project() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("layers.json");
        let other = root.path().join("other.JSON");
        let data = r#"{"ingetrazo_layers":1,"layers":[]}"#;
        let stage = |path: &PathBuf, protected: &[PathBuf]| {
            LayerTemplateExport::stage(path.clone(), data, protected)
        };
        assert!(stage(&root.path().join("layers"), std::slice::from_ref(&path)).is_err());
        let pending = stage(&other, &[]).unwrap();
        assert!(pending.publish(std::slice::from_ref(&other)).is_err());
        assert!(!other.exists());
        let first = stage(&root.path().join("layers"), &[]).unwrap();
        let second = LayerTemplateExport::stage(path.clone(), "{}", &[]).unwrap();
        first.publish(&[]).unwrap();
        assert!(second.publish(&[]).is_err());
        assert!(stage(&path, &[]).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), data);
        stage(&other, &[]).unwrap().publish(&[]).unwrap();
        assert_eq!(std::fs::read_to_string(other).unwrap(), data);
    }

    #[test]
    fn layer_template_export_rejects_invalid_names_and_sizes_before_staging() {
        let root = tempfile::tempdir().unwrap();
        let stage = |name: &str, data: &str| {
            LayerTemplateExport::stage(root.path().join(name), data, &[])
        };
        for name in ["model.fm", "model.fm.bak", "template.json.txt", "template.", "model.fm:extra.json"] {
            assert!(stage(name, "{}").is_err());
        }
        assert!(stage("empty.json", "").is_err());
        assert!(stage("large.json", &"a".repeat(formo_api::MAX_LAYER_TEMPLATE_BYTES + 1)).is_err());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }

    #[test]
    fn desktop_exports_check_the_final_extension_before_replacement() {
        let folder = tempfile::tempdir().unwrap();
        let export = |path: PathBuf| {
            let (tx, rx) = std::sync::mpsc::channel();
            save_artifact(
                "profile.csv".into(), Some(path), "CSV", "csv", b"export".to_vec(), Vec::new(),
                move |result| tx.send(result).unwrap(),
            );
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap()
        };
        for name in ["project.fm", "project.fm.bak", "recovery.IGZ"] {
            let path = folder.path().join(name);
            std::fs::write(&path, b"original").unwrap();
            assert!(export(path.clone()).is_err());
            assert_eq!(std::fs::read(path).unwrap(), b"original");
        }
        let upper = folder.path().join("profile.CSV");
        assert_eq!(export(upper.clone()).unwrap(), Some(upper));
        let bare = folder.path().join("report");
        let inferred = bare.with_extension("csv");
        assert_eq!(export(bare.clone()).unwrap(), Some(inferred.clone()));
        assert!(export(bare).is_err());
        assert_eq!(std::fs::read(inferred).unwrap(), b"export");
    }

    #[test]
    fn pat_output_protects_project_paths_and_rejects_wrong_extensions() {
        let dir = tempfile::tempdir().unwrap();
        for kind in ["lin", "pat"] {
            let open = dir.path().join(format!("open.{kind}"));
            let fm = dir.path().join("model.fm");
            for path in [&open, &fm] {
                std::fs::write(path, b"original").unwrap();
                let (tx, rx) = std::sync::mpsc::channel();
                save_patterns(
                    kind,
                    Some(path.clone()),
                    "pattern".into(),
                    vec![open.clone()],
                    move |result| {
                        tx.send(result).unwrap();
                    },
                );
                assert!(
                    rx.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap()
                        .is_err()
                );
                assert_eq!(std::fs::read(path).unwrap(), b"original");
            }
        }
    }

    #[test]
    fn save_rejects_another_projects_path_before_writing() -> std::io::Result<()> {
        use std::fs;

        let folder = tempfile::tempdir()?;
        let open = folder.path().join("open.igz");
        fs::write(&open, b"other project")?;
        let nested = folder.path().join("nested");
        fs::create_dir(&nested)?;
        let alternate_path = nested.join("..").join("open");
        let open_paths = std::slice::from_ref(&open);

        let error = write_artifact(alternate_path, Some("igz"), b"replacement", open_paths, true, None)
            .expect_err("a path alias with no extension must still match the existing project");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&open)?, b"other project");

        let (saved, warning) = write_artifact(folder.path().join("new"), Some(DOCUMENT_EXTENSION), b"new model", open_paths, true, None)?;
        assert!(warning.is_none());
        assert_eq!(saved, folder.path().join("new.fm"));
        assert_eq!(fs::read(saved)?, b"new model");
        Ok(())
    }

    #[test]
    fn native_styles_guard_first_creation_and_external_changes() -> std::io::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("styles-v1.json");
        write_settings_if_current(&path, b"one", None)?;
        assert!(write_settings_if_current(&path, b"two", None).is_err());
        let first = Some(FileStamp::of(b"one"));
        write_settings_if_current(&path, b"two", first)?;
        assert!(write_settings_if_current(&path, b"old", first).is_err());
        assert_eq!(std::fs::read(path)?, b"two");
        Ok(())
    }

    #[test]
    fn recheck_open_bytes_on_each_save_allow_save_as_and_refuse_missing_source() -> std::io::Result<()> {
        use std::fs;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("楼板.fm");
        let backup = folder.path().join("楼板.fm.bak");
        let mut source = SourceFile { path: path.clone(), stamp: Some(FileStamp::of(b"v1")) };
        fs::write(&path, b"v1")?;
        let hold = fs::File::open(&path)?;
        hold.try_lock().expect("claim test input");
        let save = |source: &SourceFile| write_artifact(path.clone(), None, b"v2", &[], true, Some(source));
        assert!(save(&source).is_err());
        drop(hold);
        assert!(!backup.exists());
        assert!(save(&source)?.1.is_none());
        assert_eq!(fs::read(&backup)?, b"v1");
        assert!(save(&source).is_err());
        source.stamp = Some(FileStamp::of(b"v2"));
        assert!(save(&source)?.1.is_none());
        assert_eq!(fs::read(&backup)?, b"v2");
        fs::write(&path, b"v3")?;
        assert!(write_artifact(path.clone(), Some("fm"), b"my edit", &[], false, Some(&source)).is_err());
        let copy = folder.path().join("另存.fm");
        write_artifact(copy.clone(), Some("fm"), b"my edit", &[], false, Some(&source))?;
        assert_eq!(fs::read(copy)?, b"my edit");
        assert_eq!(fs::read(&path)?, b"v3");
        fs::rename(&path, folder.path().join("已移动.fm"))?;
        assert!(save(&source).is_err());
        assert!(!path.exists());
        assert_eq!(fs::read(&backup)?, b"v2");
        Ok(())
    }

    #[test]
    fn stale_editor_must_preserve_the_newer_file_and_previous_backup() -> std::io::Result<()> {
        use std::fs;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("校舍.fm");
        let backup = folder.path().join("校舍.fm.bak");
        fs::write(&path, b"draft A")?;
        let original = fs::read(&path)?;
        fs::write(&backup, b"version 1")?;
        fs::write(&path, b"draft B")?;
        assert_ne!(original, fs::read(&path)?);
        let (tx, rx) = mpsc::channel();
        save_file("校舍.fm".into(), Some(path.clone()), b"stale C".to_vec(), vec![],
                  true, None, Some(SourceFile { path: path.clone(), stamp: Some(FileStamp::of(&original)) }),
                  SaveReply { sequence: 8, tx, ctx: Context::default() });
        let reply = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(fs::read(&path)?, b"draft B");
        assert_eq!(fs::read(backup)?, b"version 1");
        assert!(matches!(reply, Event::Saved(8, Err(_), ..)));
        Ok(())
    }

    #[test]
    fn saving_an_extensionless_project_does_not_retarget_its_neighbor() -> std::io::Result<()> {
        use std::fs;
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("工程");
        let neighbor = folder.path().join("工程.fm");
        fs::write(&file, b"before")?;
        fs::write(&neighbor, b"separate")?;
        let (tx, rx) = mpsc::channel();
        save_file("工程.fm".into(), Some(file.clone()), b"after".to_vec(), vec![],
                  true, None, Some(SourceFile { path: file.clone(), stamp: Some(FileStamp::of(b"before")) }),
                  SaveReply { sequence: 7, tx, ctx: Context::default() });
        let Event::Saved(7, result, stamp) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("missing save result");
        };
        let actual = result.unwrap().unwrap();
        let stamp = stamp.unwrap();
        assert_eq!(actual, file);
        assert_eq!(stamp, FileStamp::of(b"after"));
        assert_eq!(fs::read(&file)?, b"after");
        assert_eq!(fs::read(file.with_extension("bak"))?, b"before");
        let error = write_artifact(file, Some("fm"), b"dialog", &[], false, None).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(neighbor)?, b"separate");
        Ok(())
    }

    #[test]
    fn previous_version_backup_follows_the_save_preference() -> std::io::Result<()> {
        use std::fs;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("model.igz");
        let backup = folder.path().join("model.igz.bak");
        write_artifact(path.clone(), None, b"first", &[], true, None)?;
        assert!(!backup.exists());
        let (_, warning) = write_artifact(path.clone(), None, b"second", &[], true, None)?;
        assert!(warning.is_none());
        assert_eq!(fs::read(&backup)?, b"first");
        write_artifact(path.clone(), None, b"third", &[], false, None)?;
        assert_eq!(fs::read(&path)?, b"third");
        assert_eq!(fs::read(&backup)?, b"first");
        let error = write_artifact(path.clone(), None, b"fourth", &[backup.clone()], true, None)
            .expect_err("a backup bound to another tab must stop the save");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path)?, b"third");
        assert_eq!(fs::read(&backup)?, b"first");
        Ok(())
    }

    #[test]
    fn save_as_requires_an_explicit_model_destination_before_rotating_backups() -> std::io::Result<()> {
        use std::fs;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan.fm");
        let backup = dir.path().join("plan.fm.bak");
        let other = dir.path().join("plan.other");
        fs::write(&path, b"project")?;
        fs::write(&backup, b"prior")?;
        fs::write(&other, b"other")?;
        for target in [dir.path().join("plan"), other.clone(), backup.clone()] {
            assert!(write_artifact(target, Some("fm"), b"edit", &[], true, None).is_err());
            assert_eq!(fs::read(&path)?, b"project");
            assert_eq!(fs::read(&backup)?, b"prior");
            assert_eq!(fs::read(&other)?, b"other");
        }
        let source = SourceFile { path: backup.clone(), stamp: Some(FileStamp::of(b"prior")) };
        assert!(write_artifact(path.clone(), Some("fm"), b"edit", &[], true, Some(&source)).is_err());
        assert_eq!(fs::read(&path)?, b"project");
        assert_eq!(fs::read(&backup)?, b"prior");
        Ok(())
    }

    #[test]
    fn linked_backup_cannot_be_replaced_by_a_desktop_save() -> std::io::Result<()> {
        use std::fs;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan.fm");
        let backup = dir.path().join("plan.fm.bak");
        let sibling = dir.path().join("sibling.fm");
        fs::write(&path, b"project")?;
        fs::write(&sibling, b"other project")?;
        fs::hard_link(&sibling, &backup)?;
        for open in [vec![], vec![sibling.clone()]] {
            let (tx, rx) = mpsc::channel();
            save_file("plan.fm".into(), Some(path.clone()), b"edit".to_vec(), open, true, None,
                      Some(SourceFile { path: path.clone(), stamp: Some(FileStamp::of(b"project")) }),
                      SaveReply { sequence: 9, tx, ctx: Context::default() });
            assert!(matches!(rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                             Event::Saved(9, Err(_), None)));
            assert_eq!(fs::read(&path)?, b"project");
            assert_eq!(fs::read(&backup)?, b"other project");
            assert!(same_file(&backup, &sibling));
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn failed_primary_replacement_keeps_the_previous_backup() -> std::io::Result<()> {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan.fm");
        let backup = dir.path().join("plan.fm.bak");
        fs::write(&path, b"project")?;
        fs::write(&backup, b"prior")?;
        let source = SourceFile { path: path.clone(), stamp: Some(FileStamp::of(b"project")) };
        let save = || write_artifact(path.clone(), None, b"edit", &[], true, Some(&source));
        // Permit reading, locking and staging the previous version, but deny
        // the final rename of the project until this handle is closed.
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&path)?;
        assert!(save().is_err());
        assert_eq!(fs::read(&path)?, b"project");
        assert_eq!(fs::read(&backup)?, b"prior");
        drop(reader);
        assert!(save()?.1.is_none());
        assert_eq!(fs::read(&path)?, b"edit");
        assert_eq!(fs::read(&backup)?, b"project");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn failed_backup_publication_warns_after_saving_the_project() -> std::io::Result<()> {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan.fm");
        let backup = dir.path().join("plan.fm.bak");
        fs::write(&path, b"project")?;
        fs::write(&backup, b"prior")?;
        let _reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&backup)?;
        let (saved, warning) = write_artifact(path.clone(), None, b"edit", &[], true, None)?;
        assert_eq!(saved, path);
        assert!(warning.is_some());
        assert_eq!(fs::read(&path)?, b"edit");
        assert_eq!(fs::read(&backup)?, b"prior");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn saving_respects_a_concurrent_writer_to_the_backup() -> std::io::Result<()> {
        use std::fs;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan.fm");
        let backup = dir.path().join("plan.fm.bak");
        fs::write(&path, b"project")?;
        fs::write(&backup, b"prior")?;
        let writer = lease(&backup)?;
        let save = || write_artifact(path.clone(), None, b"edit", &[], true, None);
        assert!(save().is_err());
        assert_eq!(fs::read(&path)?, b"project");
        assert_eq!(fs::read(&backup)?, b"prior");
        drop(writer);
        assert!(save()?.1.is_none());
        assert_eq!(fs::read(&path)?, b"edit");
        assert_eq!(fs::read(&backup)?, b"project");
        Ok(())
    }
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn current_save_after_save_as_targets_the_open_document() {
        let path = Some(PathBuf::from("Plan.fm"));
        assert_eq!(SaveMode::As.destination(&path), None);
        assert_eq!(SaveMode::Current.destination(&path), path);
        assert_eq!(SaveMode::Current.destination(&None), None);
    }

    #[test]
    fn saved_name_is_only_sent_after_writing_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("庭院.fm");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/api/session/test/saved-name", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let saved = path.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(std::fs::read(saved).unwrap(), b"model");
            let mut input = BufReader::new(&mut stream);
            let mut length = 0;
            for line in input.by_ref().lines().map(Result::unwrap) {
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            input.read_exact(&mut body).unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), serde_json::json!({"name": "庭院.fm"}));
            write!(stream, "HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        save_file("Untitled.fm".into(), Some(path.clone()), b"model".to_vec(), vec![],
                  false, Some(url), None, SaveReply { sequence: 11, tx, ctx: Context::default() });
        let Event::Saved(11, Ok(Some(actual)), _) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("missing successful save");
        };
        assert_eq!(actual, path);
        server.join().unwrap();
    }

    #[test]
    fn confirmed_translation_requires_the_pending_command_and_its_base() {
        let ack = || GroupTranslationAck {
            session: "session".into(),
            document_id: "doc".into(),
            base_revision: "doc-1".into(),
            revision: "doc-2".into(),
            history_state: 1,
            can_undo: true,
            can_redo: false,
            translation: GroupTranslation {
                ids: vec!["a".into(), "b".into()],
                delta: [0.125, 0., 0.],
            },
        };
        let mut api = ModelingApi::default();
        api.applied(Some("doc-1".into()), Some("doc".into()));
        assert!(!api.accepts_translation(&ack()));
        api.pending_group_move = Some(ack().translation);
        assert!(api.accepts_translation(&ack()));
        let mut invalid = ack();
        invalid.translation.ids.reverse();
        assert!(!api.accepts_translation(&invalid));
        invalid = ack();
        invalid.translation.delta[0] = 4.;
        assert!(!api.accepts_translation(&invalid));
        invalid = ack();
        invalid.base_revision = "old".into();
        assert!(!api.accepts_translation(&invalid));
        invalid = ack();
        invalid.document_id = "other".into();
        assert!(!api.accepts_translation(&invalid));
        api.applied(Some("doc-2".into()), Some("doc".into()));
        assert!(!api.accepts_translation(&ack()));
    }

    #[test]
    fn lost_command_ack_reads_authoritative_state_once() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!(
            "http://{}/api/session/session",
            listener.local_addr().unwrap()
        );
        let server = std::thread::spawn(move || {
            for expected in [
                "POST /api/session/session/command?base=before",
                "GET /api/session/session",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut input = BufReader::new(&mut stream);
                let mut line = String::new();
                input.read_line(&mut line).unwrap();
                assert_eq!(line.split(" HTTP/").next().unwrap(), expected);
                let mut length = 0;
                loop {
                    line.clear();
                    input.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                }
                input.read_exact(&mut vec![0; length]).unwrap();
                if expected.starts_with("GET") {
                    let body = r#"{"session":"session","name":"Model","revision":"after","document_id":"doc","objects":[],"mesh":{"triangles":[],"edges":[]},"can_undo":true,"can_redo":false,"selected":null,"selection":[],"can_paste":false,"can_group":true,"layers":[],"active_layer":"","views":[],"current_view":null}"#;
                    write!(
                        stream,
                        "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                }
            }
        });
        let mut api = ModelingApi::default();
        api.applied(Some("before".into()), Some("doc".into()));
        let (tx, rx) = mpsc::channel();
        api.command(
            url,
            serde_json::json!({"op":"undo"}),
            Update::Clipboard,
            tx,
            Context::default(),
        );
        let Event::Snapshot(seq, Ok(ModelReply::Full(reply)), Update::Resynced) =
            rx.recv_timeout(Duration::from_secs(5)).unwrap()
        else {
            panic!("missing refresh");
        };
        assert!(api.accepts(seq));
        assert_eq!(reply.revision.as_deref(), Some("after"));
        api.applied(reply.revision, reply.document_id);
        assert!(!api.accepts(seq));
        server.join().unwrap();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn native_download(
    host: crate::native::Projects, session: String, revision: String,
    view: crate::native::Capture,
    path: Option<PathBuf>, reply: SaveReply,
) {
    std::thread::spawn(move || {
        let bytes = host.save(&session, &revision, Some(&view));
        deliver(&reply.tx, &reply.ctx, Event::Downloaded(reply.sequence, bytes, path));
    });
}

fn deliver(tx: &Sender<Event>, ctx: &Context, event: Event) {
    if tx.send(event).is_ok() {
        ctx.request_repaint();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dispatch(future: impl Future<Output = ()> + Send + 'static) {
    std::thread::spawn(move || pollster::block_on(future));
}

#[cfg(target_arch = "wasm32")]
fn dispatch(future: impl Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(future);
}
