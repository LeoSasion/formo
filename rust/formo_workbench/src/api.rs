use eframe::egui::Context;
use serde::Deserialize;
use serde_json::Value;
use std::sync::mpsc::Sender;

use crate::viewport::{HomeCamera, RenderScene};
use std::path::PathBuf;

#[derive(Deserialize)]
pub(crate) struct Object {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub material: Option<String>,
    pub bounds: Option<[[f32; 3]; 2]>,
    #[serde(default)]
    pub depth: usize,
    pub layer: String,
    pub hidden: bool,
    pub locked: bool,
    pub editable: bool,
}

#[derive(Clone, Deserialize)]
pub(crate) struct Layer {
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

#[derive(Clone, Deserialize)]
pub(crate) struct SavedView {
    pub id: String,
    pub name: String,
    pub camera: Option<HomeCamera>,
    #[cfg(windows)]
    #[serde(default)]
    pub photo: Option<crate::app::photo_match::PhotoInfo>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
pub(crate) struct SceneAnimation {
    pub enabled: bool,
    pub transition: f32,
    pub pause: f32,
}

impl Default for SceneAnimation {
    fn default() -> Self {
        Self {
            enabled: true,
            transition: 2.0,
            pause: 1.0,
        }
    }
}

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

#[derive(Deserialize)]
pub(crate) struct Snapshot {
    pub revision: Option<String>,
    pub document_id: Option<String>,
    #[serde(default)]
    pub group_splices: Option<Vec<GroupSplice>>,
    #[serde(default)]
    pub placement_only: bool,
    pub session: String,
    pub name: String,
    pub objects: Option<Vec<Object>>,
    #[serde(default)]
    pub hidden_objects_changed: bool,
    #[serde(default, deserialize_with = "crate::viewport::shared_geometry::deserialize")]
    pub mesh: Option<RenderScene>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub selected: Option<String>,
    pub selection: Vec<String>,
    pub can_paste: bool,
    pub can_group: bool,
    pub layers: Vec<Layer>,
    pub active_layer: String,
    pub views: Vec<SavedView>,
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
    #[serde(default)]
    pub edit_path: Vec<String>,
    #[serde(default)]
    pub editable_edges: Option<Vec<String>>,
    #[serde(default)]
    pub materials: Vec<Material>,
}

#[derive(Clone, Copy)]
pub(crate) enum Update {
    Replaced,
    Opened,
    Context {
        save: bool,
    },
    Clipboard,
    Resynced,
    #[cfg(not(target_arch = "wasm32"))]
    BimSelection,
    SceneShown,
    Edited {
        select_result: bool,
        line: bool,
    },
}

pub(crate) enum Event {
    Snapshot(u64, Result<ModelReply, String>, Update),
    Picked(Result<Option<PickedFile>, String>),
    Downloaded(Result<Vec<u8>, String>),
    Saved(Result<Option<PathBuf>, String>),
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
}

#[cfg(target_arch = "wasm32")]
impl InitialSession {
    pub(crate) fn prepare() -> (ModelingApi, Self, impl FnOnce() + Send) {
        let (tx, reply) = futures_channel::oneshot::channel();
        let mut modeling = ModelingApi::default();
        let sequence = modeling.next_snapshot_sequence();
        let request = initial_session_request("");
        let start = move || {
            fetch_response(request, move |response| {
                if let Err(response) = tx.send(response) {
                    Self::receive(sequence, response, Self::close_unused);
                }
            });
        };
        (
            modeling,
            Self {
                reply: Some(reply),
                sequence,
            },
            start,
        )
    }

    pub(crate) fn attach(mut self, tx: Sender<Event>, ctx: Context) {
        let mut reply = self.reply.take().expect("initial session already attached");
        let sequence = self.sequence;
        let complete = move |response| {
            Self::receive(sequence, response, move |event| match tx.send(event) {
                Ok(()) => ctx.request_repaint(),
                Err(error) => Self::close_unused(error.0),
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
        complete: impl FnOnce(Event) + Send + 'static,
    ) {
        ModelingApi::complete_snapshot(sequence, Update::Replaced, None, response, complete);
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
        if let Some(reply) = &mut self.reply
            && let Ok(Some(response)) = reply.try_recv()
        {
            Self::receive(self.sequence, response, Self::close_unused);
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
            start_in_frame: request.body.as_ref().is_some_and(|(_, bytes)| bytes.len() <= 4096),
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

    fn next_snapshot_sequence(&mut self) -> u64 {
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
        let sequence = self.next_snapshot_sequence();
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
            Ok((status, _, bytes)) => {
                (Err(checked_error(status, &bytes)), update, status >= 500)
            }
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

pub(crate) fn download(url: String, tx: Sender<Event>, ctx: Context) {
    fetch(Request::get(url), move |response| {
        deliver(&tx, &ctx, Event::Downloaded(response));
    });
}

pub(crate) fn pick_file(tx: Sender<Event>, ctx: Context) {
    pick_bytes("FORMO model", &["igz"], move |result| {
        deliver(&tx, &ctx, Event::Picked(result));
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
        let dialog = rfd::AsyncFileDialog::new().add_filter(label, extensions);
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
                    if byte_limit.is_some() {
                        let length = path.metadata().map_err(|err| err.to_string())?.len();
                        bytes_left = bytes_left
                            .checked_sub(length)
                            .ok_or("The selected files exceed the import size limit.")?;
                    }
                    read_asset(path)
                })
                .collect(),
        );
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pick_project(path: PathBuf, tx: Sender<Event>, ctx: Context) {
    dispatch(async move {
        deliver(&tx, &ctx, Event::Picked(read_asset(path).map(Some)));
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn read_asset(path: PathBuf) -> Result<PickedFile, String> {
    let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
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
    tx: Sender<Event>,
    ctx: Context,
) {
    save_desktop_artifact(
        name,
        path,
        "FORMO model",
        "igz",
        bytes,
        open_paths,
        move |result| deliver(&tx, &ctx, Event::Saved(result)),
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_artifact(
    name: String,
    path: Option<PathBuf>,
    label: &'static str,
    extension: &'static str,
    bytes: Vec<u8>,
    receive: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    save_desktop_artifact(name, path, label, extension, bytes, Vec::new(), receive);
}

#[cfg(not(target_arch = "wasm32"))]
fn save_desktop_artifact(
    name: String,
    path: Option<PathBuf>,
    label: &'static str,
    extension: &'static str,
    bytes: Vec<u8>,
    open_paths: Vec<PathBuf>,
    receive: impl FnOnce(Result<Option<PathBuf>, String>) + Send + 'static,
) {
    dispatch(async move {
        let path = match path {
            Some(path) => Some(path),
            None => rfd::AsyncFileDialog::new()
                .add_filter(label, &[extension])
                .set_file_name(name)
                .save_file()
                .await
                .map(|file| file.path().to_owned()),
        };
        let result = path
            .map(|path| write_artifact(path, extension, &bytes, &open_paths))
            .transpose()
            .map_err(|error| error.to_string());
        receive(result);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn write_artifact(
    mut path: PathBuf,
    extension: &str,
    bytes: &[u8],
    open_paths: &[PathBuf],
) -> std::io::Result<PathBuf> {
    if path.extension().is_none() {
        path.set_extension(extension);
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
    write_model(&path, bytes)?;
    Ok(path)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || std::fs::canonicalize(a)
            .ok()
            .zip(std::fs::canonicalize(b).ok())
            .is_some_and(|(a, b)| a == b)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_model(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_file(
    name: String,
    _path: Option<PathBuf>,
    bytes: Vec<u8>,
    tx: Sender<Event>,
    ctx: Context,
) {
    save_artifact(name, _path, "FORMO model", "igz", bytes, move |result| {
        deliver(&tx, &ctx, Event::Saved(result));
    });
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_artifact(
    name: String,
    _path: Option<PathBuf>,
    _label: &'static str,
    _extension: &'static str,
    bytes: Vec<u8>,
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
    request.headers.insert("X-Formo-Geometry", crate::viewport::shared_geometry::FORMAT);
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
    let first = fetch.as_mut().poll(&mut TaskContext::from_waker(Waker::noop()));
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
    use super::*;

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

        let error = write_artifact(alternate_path, "igz", b"replacement", open_paths)
            .expect_err("a path alias with no extension must still match the existing project");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&open)?, b"other project");

        let saved = write_artifact(folder.path().join("new"), "igz", b"new model", open_paths)?;
        assert_eq!(saved, folder.path().join("new.igz"));
        assert_eq!(fs::read(saved)?, b"new model");
        Ok(())
    }
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn confirmed_translation_requires_the_pending_command_and_its_base() {
        let ack = || GroupTranslationAck {
            session: "session".into(),
            document_id: "doc".into(),
            base_revision: "doc-1".into(),
            revision: "doc-2".into(),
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
