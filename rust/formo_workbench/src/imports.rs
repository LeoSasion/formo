use std::{
    collections::BTreeMap,
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{self, Context, Layout, RichText, Ui, Vec2};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

use super::{Action, Workbench};
use crate::{
    api::{self, PickedFile, Request, Snapshot, Update},
    chrome,
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "imports/native_preferences.rs"]
mod native_preferences;

const MAX_BUNDLE: u32 = 128 * 1024 * 1024;
const MAX_FILES: usize = 256;
const OBJ_EXTENSIONS: &[&str] = &[
    "obj", "mtl", "png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp", "tga",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Obj,
    Dxf,
    Stl,
    Glb,
}

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Self::Obj => "obj",
            Self::Dxf => "dxf",
            Self::Stl => "stl",
            Self::Glb => "glb",
        }
    }

    fn title(self, app: &Workbench) -> &'static str {
        match self {
            Self::Obj => app.t("Import OBJ", "导入 OBJ"),
            Self::Dxf => app.t("Import DXF", "导入 DXF"),
            Self::Stl => app.t("Import STL", "导入 STL"),
            Self::Glb => app.t("Import GLB", "导入 GLB"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Unit {
    Mm,
    Cm,
    M,
    In,
    Ft,
}

impl Unit {
    pub(super) const ALL: [Self; 5] = [Self::Mm, Self::Cm, Self::M, Self::In, Self::Ft];

    pub(super) fn label(self, app: &Workbench) -> &'static str {
        match self {
            Self::Mm => app.t("Millimeters (mm)", "毫米（mm）"),
            Self::Cm => app.t("Centimeters (cm)", "厘米（cm）"),
            Self::M => app.t("Meters (m)", "米（m）"),
            Self::In => app.t("Inches (in)", "英寸（in）"),
            Self::Ft => app.t("Feet (ft)", "英尺（ft）"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
struct Preferences {
    obj_unit: Unit,
    dxf_unit: Unit,
    dxf_make_faces: bool,
    #[serde(default)]
    navigation: crate::viewport::NavigationPreferences,
    #[serde(default)]
    save: super::document_preferences::SavePreferences,
    #[serde(default)]
    group_edit: super::document_preferences::GroupPreferences,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum PreferencePage {
    #[cfg(not(target_arch = "wasm32"))]
    Figure,
    #[default]
    General,
    GroupEdit,
    Save,
    Import,
}

const PREFERENCES_ENDPOINT: &str = "/api/import-preferences?general=1&document=1";

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    Header,
    Geometry,
    Preference,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Simplification {
    None,
    #[default]
    Principal,
    All,
}

#[derive(Deserialize)]
struct Prepared {
    id: String,
    name: String,
    unit: Unit,
    reason: Reason,
    make_faces: bool,
    #[serde(default)]
    simplify_mode: Simplification,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(default)]
    companions: Vec<Companion>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Deserialize)]
struct Companion {
    owner: String,
    reference: String,
    kind: String,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct CompanionSearch {
    root: std::path::PathBuf,
    remaining: usize,
    passes: u8,
}

#[derive(Deserialize)]
struct Applied {
    document: Snapshot,
    imported: Report,
}

#[derive(Deserialize)]
struct Report {
    name: String,
    edges: Option<usize>,
    groups: Option<usize>,
    outline_faces: Option<usize>,
    points: Option<usize>,
    #[serde(default)]
    skipped: BTreeMap<String, usize>,
}

enum Event {
    Picked(String, Format, Result<Vec<PickedFile>, String>),
    Collected(String, Format, Vec<PickedFile>),
    Preferences(Result<Preferences, String>),
    PreferencesSaved(Result<Preferences, String>),
    NavigationLoaded(Result<Preferences, String>),
    Prepared(Format, Result<Prepared, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Companions(Format, Prepared, CompanionSearch, Vec<PickedFile>),
    Applied(Format, Box<Result<Applied, String>>),
}

pub(super) struct Imports {
    #[cfg(not(target_arch = "wasm32"))]
    figure: super::scale_figure::Editor,
    events: (Sender<Event>, Receiver<Event>),
    preferences: Option<Preferences>,
    pub(super) navigation: crate::viewport::NavigationPreferences,
    page: PreferencePage,
    pub(super) save: super::document_preferences::SavePreferences,
    pub(super) group_edit: super::document_preferences::GroupPreferences,
    confirm: Option<(Format, Prepared)>,
    failure: Option<(String, String)>,
    notice: Option<(String, f64)>,
    staged: Option<(String, Format, Vec<PickedFile>)>,
    file_names: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    companion_search: Option<CompanionSearch>,
}

impl Default for Imports {
    fn default() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            figure: Default::default(),
            events: mpsc::channel(),
            preferences: None,
            navigation: Default::default(),
            page: PreferencePage::default(),
            save: Default::default(),
            group_edit: Default::default(),
            confirm: None,
            failure: None,
            notice: None,
            staged: None,
            file_names: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            companion_search: None,
        }
    }
}

impl Imports {
    pub(super) fn clear_notice(&mut self) {
        self.notice = None;
    }

    #[cfg(windows)]
    pub(super) fn show_import_category(&mut self) {
        self.page = PreferencePage::Import;
    }
}

fn receive<T: DeserializeOwned>(bytes: Result<Vec<u8>, String>) -> Result<T, String> {
    bytes.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|err| err.to_string()))
}

fn primary(file: &PickedFile, format: Format) -> bool {
    Path::new(&file.name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(format.ext()))
}

// Web intake can span several drops or file dialogs. Check the combined
// selection before changing it, counting the last version of each file.
fn stage_files(
    staged: &mut Vec<PickedFile>,
    files: Vec<PickedFile>,
    byte_limit: usize,
) -> Result<(), String> {
    let mut sizes = BTreeMap::new();
    for file in staged.iter().chain(&files) {
        sizes.insert(&file.name, file.bytes.len());
        if sizes.len() > MAX_FILES {
            return Err("The selected files exceed the import size limit.".into());
        }
    }
    if sizes.values().try_fold(byte_limit, |left, &size| left.checked_sub(size)).is_none() {
        return Err("The selected files exceed the import size limit.".into());
    }
    for file in files {
        if let Some(old) = staged.iter_mut().find(|old| old.name == file.name) {
            *old = file;
        } else {
            staged.push(file);
        }
    }
    Ok(())
}

fn bundle(files: Vec<PickedFile>, format: Format, supplement: bool) -> Result<Vec<u8>, String> {
    if files.iter().filter(|file| primary(file, format)).count() != usize::from(!supplement) {
        return Err(format!(
            "Select exactly one {} file.",
            format.ext().to_uppercase()
        ));
    }
    let root = files
        .iter()
        .find(|file| primary(file, format))
        .and_then(|file| file.path.as_deref())
        .and_then(Path::parent);
    let entries: Vec<_> = files
        .iter()
        .map(|file| {
            let name = match (root, &file.path) {
                (Some(root), Some(path)) => path
                    .strip_prefix(root)
                    .ok()
                    .map(|path| path.to_string_lossy().replace('\\', "/")),
                _ => None,
            };
            json!({"name": name.as_deref().unwrap_or(&file.name), "size": file.bytes.len()})
        })
        .collect();
    let header = serde_json::to_vec(&entries).map_err(|err| err.to_string())?;
    let size = 4 + header.len() + files.iter().map(|file| file.bytes.len()).sum::<usize>();
    if size > MAX_BUNDLE as usize || header.len() > 64 * 1024 || files.len() > MAX_FILES {
        return Err("The selected files exceed the import size limit.".to_owned());
    }
    let mut result = Vec::with_capacity(size);
    result.extend_from_slice(&(header.len() as u32).to_le_bytes());
    result.extend_from_slice(&header);
    for file in files {
        result.extend_from_slice(&file.bytes);
    }
    Ok(result)
}

#[cfg(not(target_arch = "wasm32"))]
impl CompanionSearch {
    fn from_obj(files: &[PickedFile]) -> Option<Self> {
        let root = files
            .iter()
            .find(|file| primary(file, Format::Obj))?
            .path
            .as_deref()?
            .parent()?
            .canonicalize()
            .ok()?;
        Some(Self {
            root,
            remaining: (MAX_BUNDLE as usize)
                .saturating_sub(files.iter().map(|file| file.bytes.len()).sum()),
            passes: 0,
        })
    }

    fn collect(&mut self, companions: &[Companion]) -> Vec<PickedFile> {
        let mut files = BTreeMap::new();
        for item in companions {
            let reference = item.reference.replace('\\', "/");
            let path = Path::new(&reference);
            let extension = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !match item.kind.as_str() {
                "mtl" => extension == "mtl",
                "texture" => OBJ_EXTENSIONS[2..].contains(&extension.as_str()),
                _ => false,
            } {
                continue;
            }
            let (Some(parent), Some(name)) = (Path::new(&item.owner).parent(), path.file_name())
            else {
                continue;
            };
            for relative in [
                relative_companion(parent, path),
                relative_companion(parent, Path::new(name)),
            ]
            .into_iter()
            .flatten()
            {
                let Some(path) = file_below(&self.root, &relative) else {
                    continue;
                };
                let name = relative.to_string_lossy().replace('\\', "/");
                if files.contains_key(&name) {
                    break;
                }
                let Ok(metadata) = path.metadata() else {
                    continue;
                };
                if !metadata.is_file() || metadata.len() > self.remaining as u64 {
                    continue;
                }
                let Ok(bytes) = std::fs::read(path) else {
                    continue;
                };
                if bytes.len() > self.remaining {
                    continue;
                }
                self.remaining -= bytes.len();
                files.insert(
                    name.clone(),
                    PickedFile {
                        name,
                        bytes,
                        path: None,
                    },
                );
                break;
            }
        }
        self.passes += 1;
        files.into_values().collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn relative_companion(parent: &Path, source: &Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let mut relative = std::path::PathBuf::new();
    for part in parent.components().chain(source.components()) {
        match part {
            Component::Normal(name) if !name.to_string_lossy().contains(':') => relative.push(name),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return None,
        }
    }
    Some(relative)
}

#[cfg(not(target_arch = "wasm32"))]
fn file_below(root: &Path, relative: &Path) -> Option<std::path::PathBuf> {
    let mut path = root.to_owned();
    for part in relative {
        path.push(part);
        let metadata = path.symlink_metadata().ok()?;
        if metadata.file_type().is_symlink() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return None;
            }
        }
    }
    Some(path)
}

impl Workbench {
    pub(super) fn import_modal(&self) -> bool {
        self.imports.staged.is_some()
            || self.imports.preferences.is_some()
            || self.imports.confirm.is_some()
            || self.imports.failure.is_some()
    }

    pub(super) fn import_status(&self, ctx: &Context) -> Option<&str> {
        let (notice, until) = self.imports.notice.as_ref()?;
        (ctx.input(|i| i.time) < *until).then_some(notice.as_str())
    }

    fn import_request(
        &mut self,
        ctx: &Context,
        request: Request,
        reply: impl FnOnce(Result<Vec<u8>, String>) -> Event + Send + 'static,
    ) {
        self.busy = true;
        self.error = None;
        let (tx, ctx) = (self.imports.events.0.clone(), ctx.clone());
        api::fetch(request, move |result| {
            let _ = tx.send(reply(result));
            ctx.request_repaint();
        });
    }

    pub(super) fn open_import_preferences(&mut self, ctx: &Context) {
        chrome::system_swatch(ctx, true);
        if self.imports.navigation.accent == chrome::Accent::System {
            chrome::apply_appearance(ctx, self.imports.navigation);
        }
        if self.is_native() {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(host) = &self.native {
                self.imports.figure = super::scale_figure::Editor::new(host.figure());
            }
            self.imports.page = if self.edit_path.is_empty() {
                PreferencePage::General
            } else {
                PreferencePage::GroupEdit
            };
            self.imports.preferences = Some(Preferences {
                navigation: self.imports.navigation,
                save: self.imports.save,
                group_edit: self.imports.group_edit,
                obj_unit: Unit::M,
                dxf_unit: Unit::Mm,
                dxf_make_faces: false,
            });
            return;
        }
        let url = format!("{}{}", self.endpoint, PREFERENCES_ENDPOINT);
        self.imports.page = PreferencePage::General;
        self.import_request(ctx, Request::get(url), |result| {
            Event::Preferences(receive(result))
        });
    }

    pub(super) fn load_navigation_preferences(&self, ctx: &Context) {
        let url = format!("{}{}", self.endpoint, PREFERENCES_ENDPOINT);
        let (sender, context) = (self.imports.events.0.clone(), ctx.clone());
        api::fetch(Request::get(url), move |result| {
            let _ = sender.send(Event::NavigationLoaded(receive(result)));
            context.request_repaint();
        });
    }

    fn apply_navigation_preferences(
        &mut self,
        ctx: &Context,
        navigation: crate::viewport::NavigationPreferences,
    ) {
        self.imports.navigation = navigation;
        chrome::apply_appearance(ctx, navigation);
        ctx.data_mut(|state| {
            state.insert_temp(egui::Id::new("navigation-preferences"), navigation)
        });
        if navigation.chinese != self.chinese {
            self.switch_language();
        }
    }

    pub(super) fn apply_save_preferences(
        &mut self,
        save: super::document_preferences::SavePreferences,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.imports.save.auto_recovery != save.auto_recovery
            || self.imports.save.recovery_minutes != save.recovery_minutes
        {
            self.projects.rearm_backup(save, self.dirty);
        }
        self.imports.save = save;
    }

    fn apply_workbench_preferences(&mut self, ctx: &Context, preferences: Preferences) {
        self.apply_navigation_preferences(ctx, preferences.navigation);
        self.apply_save_preferences(preferences.save);
        let changed = self.imports.group_edit != preferences.group_edit;
        self.imports.group_edit = preferences.group_edit;
        if changed
            && !self.edit_path.is_empty()
            && !self.busy
            && let Some(url) = self.session_url("")
        {
            self.begin();
            self.modeling.snapshot(
                Request::get(url),
                Update::Edited {
                    select_result: false,
                    line: false,
                },
                self.client.0.clone(),
                ctx.clone(),
            );
        }
    }

    pub(super) fn choose_import(&mut self, ctx: &Context, format: Format) {
        let Some(session) = self.session.clone() else { return };
        #[cfg(not(target_arch = "wasm32"))]
        api::use_document_directory(self.document_path.as_deref());
        self.busy = true;
        self.error = None;
        self.imports.notice = None;
        let (tx, ctx) = (self.imports.events.0.clone(), ctx.clone());
        let (label, extensions) = match format {
            Format::Obj => (
                self.t("OBJ, materials and textures", "OBJ、材质和贴图"),
                OBJ_EXTENSIONS,
            ),
            Format::Dxf => ("AutoCAD DXF", &["dxf"][..]),
            Format::Stl => ("STL mesh", &["stl"][..]),
            Format::Glb => ("Binary glTF", &["glb"][..]),
        };
        api::pick_assets(
            label,
            extensions,
            matches!(format, Format::Obj),
            Some(MAX_BUNDLE),
            move |result| {
                let _ = tx.send(Event::Picked(session, format, result));
                ctx.request_repaint();
            },
        );
    }

    fn import_error(&mut self, format: Option<Format>, error: String) {
        let title = match format {
            Some(Format::Obj) => self.t("OBJ import failed", "导入 OBJ 失败"),
            Some(Format::Dxf) => self.t("DXF import failed", "导入 DXF 失败"),
            Some(Format::Stl) => self.t("STL import failed", "导入 STL 失败"),
            Some(Format::Glb) => self.t("GLB import failed", "导入 GLB 失败"),
            None => self.t("Import preferences", "导入偏好设置"),
        };
        self.imports.failure = Some((title.to_owned(), error));
    }

    pub(super) fn accept_file_drop(&mut self, ctx: &Context) {
        let (hovered, files) = ctx.input(|input| {
            (
                input.raw.hovered_files.clone(),
                input.raw.dropped_files.clone(),
            )
        });
        if !hovered.is_empty() && !self.busy {
            let names: Vec<_> = hovered
                .iter()
                .filter_map(|file| file.path.as_ref())
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy())
                .collect();
            let invalid = if self.is_native() {
                hovered.len() > 1 || names.iter().any(|name| !api::DOCUMENT_EXTENSIONS.contains(&extension(name).as_str()))
            } else { !names.is_empty()
                && names.iter().all(|name| {
                    let ext = extension(name);
                    !api::DOCUMENT_EXTENSIONS.contains(&ext.as_str())
                        && !matches!(ext.as_str(), "obj" | "dxf")
                        && (cfg!(target_arch = "wasm32") || !matches!(ext.as_str(), "stl" | "glb"))
                }) };
            let label = if invalid {
                self.t("Unsupported file type", "格式不支持")
            } else if self.is_native() || self.session.is_none() {
                self.t("Drop to open a model", "松开以打开模型")
            } else {
                self.t("Drop to open or import files", "松开以打开或导入文件")
            };
            let area = ctx.content_rect().shrink2(Vec2::new(30.0, 91.0));
            if area.is_positive() {
                let paint = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    egui::Id::new("file-drop"),
                ));
                let c = chrome::context_colors(ctx);
                let [r, g, b, _] = c.panel.to_array();
                paint.rect_filled(
                    area,
                    2.0,
                    egui::Color32::from_rgba_unmultiplied(r, g, b, 244),
                );
                paint.rect_stroke(
                    area,
                    2.0,
                    egui::Stroke::new(1.0_f32, if invalid { c.error } else { c.marker }),
                    egui::StrokeKind::Inside,
                );
                paint.text(
                    area.center() - Vec2::new(0.0, 14.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    egui::FontId::new(22.0, chrome::heading_family()),
                    if invalid { c.error } else { c.ink },
                );
                if !names.is_empty() {
                    paint.with_clip_rect(area.shrink(10.0)).text(
                        area.center() + Vec2::new(0.0, 18.0),
                        egui::Align2::CENTER_CENTER,
                        names.join(", "),
                        egui::FontId::proportional(16.0),
                        c.muted,
                    );
                }
            }
        }
        if files.is_empty() || self.busy || self.confirm.is_some() || self.imports.confirm.is_some() {
            return;
        }
        let exts: Vec<_> = files
            .iter()
            .map(|file| {
                extension(
                    file.path
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .and_then(|name| name.to_str())
                        .unwrap_or(&file.name),
                )
            })
            .collect();
        if exts.len() == 1
            && api::DOCUMENT_EXTENSIONS.contains(&exts[0].as_str())
            && self.imports.staged.is_none()
        {
            let (tx, ctx) = (self.client.0.clone(), ctx.clone());
            self.begin();
            api::read_dropped_assets(files, api::model_byte_limit(self.is_native()), move |result| {
                let _ = tx.send(api::Event::Picked(result.map(|mut files| files.pop())));
                ctx.request_repaint();
            });
            return;
        }
        if self.is_native() {
            self.error = Some(self.t("Drop one supported FM document at a time.", "独立版一次只支持拖入一个可读取的 FM 模型。").into());
            return;
        }
        let format = if exts.len() == 1 && exts[0] == "dxf" {
            Some(Format::Dxf)
        } else if !cfg!(target_arch = "wasm32") && exts.len() == 1 && exts[0] == "stl" {
            Some(Format::Stl)
        } else if !cfg!(target_arch = "wasm32") && exts.len() == 1 && exts[0] == "glb" {
            Some(Format::Glb)
        } else if exts
            .iter()
            .all(|ext| OBJ_EXTENSIONS.contains(&ext.as_str()))
            && (exts.iter().any(|ext| ext == "obj") || cfg!(target_arch = "wasm32"))
        {
            Some(Format::Obj)
        } else {
            None
        };
        if let (Some(format), Some(session)) = (format, self.session.clone()) {
            self.begin();
            let (tx, ctx) = (self.imports.events.0.clone(), ctx.clone());
            api::read_dropped_assets(files, Some(MAX_BUNDLE), move |result| {
                let _ = tx.send(Event::Picked(session, format, result));
                ctx.request_repaint();
            });
        } else {
            self.import_error(
                None,
                self.t(
                    "Drop one FORMO project, or open a project before importing a supported model.",
                    "请拖入一个 FORMO 工程，或打开项目后再导入受支持的模型。",
                )
                .to_owned(),
            );
        }
    }

    pub(super) fn poll_imports(&mut self, ctx: &Context) {
        while let Ok(event) = self.imports.events.1.try_recv() {
            if let Event::NavigationLoaded(result) = event {
                if let Ok(preferences) = result {
                    self.apply_workbench_preferences(ctx, preferences);
                }
                continue;
            }
            if let Event::Picked(session, ..) | Event::Collected(session, ..) = &event
                && self.session.as_ref() != Some(session)
            {
                // A new session owns its own busy state and undo history.
                continue;
            }
            self.busy = false;
            match event {
                Event::Picked(session, format, Ok(files))
                    if cfg!(target_arch = "wasm32") && !files.is_empty() =>
                {
                    let result = if let Some((owner, kind, staged)) = &mut self.imports.staged
                        && owner == &session && *kind == format
                    {
                        stage_files(staged, files, MAX_BUNDLE as usize)
                    } else {
                        let mut staged = Vec::new();
                        stage_files(&mut staged, files, MAX_BUNDLE as usize).map(|()| {
                            self.imports.staged = Some((session, format, staged));
                        })
                    };
                    if let Err(error) = result {
                        self.import_error(Some(format), error);
                    }
                }
                Event::Picked(_, format, Ok(files)) | Event::Collected(_, format, files)
                    if !files.is_empty() =>
                {
                    self.imports.file_names = files.iter().map(|file| file.name.clone()).collect();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        self.imports.companion_search = if matches!(format, Format::Obj) {
                            CompanionSearch::from_obj(&files)
                        } else {
                            None
                        };
                    }
                    let result = bundle(files, format, false);
                    match result {
                        Ok(bytes) => {
                            let Some(base) = self.session_url("import-prepare") else {
                                continue;
                            };
                            let url = format!("{base}?kind={}", format.ext());
                            #[cfg(not(target_arch = "wasm32"))]
                            let url = if self.imports.companion_search.is_some() {
                                url + "&discover=1"
                            } else {
                                url
                            };
                            self.import_request(ctx, Request::upload(url, bytes), move |result| {
                                Event::Prepared(format, receive(result))
                            });
                        }
                        Err(error) => self.import_error(Some(format), error),
                    }
                }
                Event::Picked(_, _, Ok(_)) | Event::Collected(..) => {}
                Event::Picked(_, format, Err(error))
                | Event::Prepared(format, Err(error)) => {
                    self.import_error(Some(format), error);
                }
                Event::NavigationLoaded(_) => unreachable!(),
                Event::Preferences(Ok(mut preferences)) => {
                    preferences.navigation.chinese = self.chinese;
                    self.imports.preferences = Some(preferences);
                }
                Event::PreferencesSaved(Ok(preferences)) => {
                    self.apply_workbench_preferences(ctx, preferences);
                    self.imports.preferences = None;
                }
                Event::Preferences(Err(error)) | Event::PreferencesSaved(Err(error)) => {
                    self.import_error(None, error);
                }
                Event::Prepared(format, Ok(prepared)) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(mut search) = self.imports.companion_search.take()
                        && search.passes < 2
                        && search.remaining > 0
                        && !prepared.companions.is_empty()
                    {
                        self.busy = true;
                        let (tx, ctx) = (self.imports.events.0.clone(), ctx.clone());
                        std::thread::spawn(move || {
                            let files = search.collect(&prepared.companions);
                            let _ = tx.send(Event::Companions(format, prepared, search, files));
                            ctx.request_repaint();
                        });
                        continue;
                    }
                    self.imports.confirm = Some((format, prepared));
                }
                #[cfg(not(target_arch = "wasm32"))]
                Event::Companions(format, prepared, search, files) => {
                    if files.is_empty() {
                        self.imports.confirm = Some((format, prepared));
                    } else if let Some(base) = self.session_url("import-companions") {
                        match bundle(files, format, true) {
                            Ok(bytes) => {
                                self.imports.companion_search = Some(search);
                                let url = format!("{base}?id={}", prepared.id);
                                self.import_request(
                                    ctx,
                                    Request::upload(url, bytes),
                                    move |result| Event::Prepared(format, receive(result)),
                                );
                            }
                            Err(error) => {
                                self.import_error(Some(format), error);
                                api::fetch(
                                    api::json_request(
                                        self.session_url("import-cancel").unwrap(),
                                        json!({"id": prepared.id}),
                                    ),
                                    |_| {},
                                );
                            }
                        }
                    }
                }
                Event::Applied(format, applied) => match *applied {
                    Ok(Applied { document, imported }) => {
                        self.apply_snapshot(
                            document,
                            Update::Edited {
                                select_result: false,
                                line: false,
                            },
                            None,
                        );
                        let notice = self.import_report(&imported);
                        self.imports.notice = Some((notice, ctx.input(|i| i.time) + 12.));
                        ctx.request_repaint_after(std::time::Duration::from_secs(12));
                    }
                    Err(error) => self.import_error(Some(format), error),
                },
            }
        }
    }

    fn import_report(&self, report: &Report) -> String {
        let mut parts = vec![format!("{} {}", self.t("Imported", "已导入"), report.name)];
        if let (Some(edges), Some(groups)) = (report.edges, report.groups) {
            parts.push(format!(
                "{edges} {} · {groups} {}",
                self.t("edges", "条边"),
                self.t("groups", "个组")
            ));
        }
        if let Some(faces) = report.outline_faces.filter(|&count| count > 0) {
            parts.push(format!("{faces} {}", self.t("outline faces", "个轮廓面")));
        }
        if let Some(points) = report.points.filter(|&count| count > 0) {
            parts.push(format!("{points} {}", self.t("guide points", "个辅助点")));
        }
        if !report.skipped.is_empty() {
            let skipped = report
                .skipped
                .iter()
                .map(|(kind, count)| format!("{kind} ×{count}"))
                .collect::<Vec<_>>()
                .join(", ");
            parts.push(format!("{} {skipped}", self.t("Skipped", "已跳过")));
        }
        parts.join(" · ")
    }

    fn import_units(&self, ui: &mut Ui, id: &str, label: &str, unit: &mut Unit) {
        let width = ui.available_width();
        let mut combo = |ui: &mut Ui, field| {
            chrome::combo_box(id)
                .width(field)
                .selected_text(unit.label(self))
                .show_ui(ui, |ui| {
                    for choice in Unit::ALL {
                        chrome::combo_option(ui, unit, choice, choice.label(self));
                    }
                });
        };
        if width >= 365. {
            let field = (width * 0.47).min(240.);
            let label_width = width - field - ui.spacing().item_spacing.x;
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_width, 34.),
                    Layout::left_to_right(egui::Align::Center),
                    |ui| ui.label(label),
                );
                combo(ui, field);
            });
        } else {
            ui.label(label);
            combo(ui, width.min(240.));
        }
    }

    fn import_heading(&self, ui: &mut Ui, title: &str) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui
                    .button("×")
                    .on_hover_text(self.t("Close", "关闭"))
                    .clicked();
            });
        });
        ui.add_space(14.);
        close
    }

    fn import_preferences_dialog(&mut self, ctx: &Context) {
        let Some(mut draft) = self.imports.preferences.take() else {
            return;
        };
        let mut close = false;
        let mut save = false;
        let mut navigate = None;
        let mut page = self.imports.page;
        let appearance = |p: crate::viewport::NavigationPreferences| {
            (p.interface_theme, p.window_temperature_kelvin, p.accent)
        };
        let before = appearance(draft.navigation);
        let modal = chrome::modal(ctx, "import_preferences", |ui| {
            let width = chrome::dialog_width(ctx, 780.0);
            let height = chrome::dialog_body_height(ctx).min(512.0);
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.heading(
                    RichText::new(self.t("Preferences", "偏好设置")).font(chrome::medium(24.0)),
                );
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    close = self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), !self.busy)
                        .clicked();
                });
            });
            ui.add_space(24.0);

            // Keep the category list independent of the page scroll position, including
            // on short windows, with Save and Cancel always outside both scroll areas.
            let (_, mut body) = ui.allocate_space(Vec2::new(width, height));
            // Keep the longest English caption and all three theme icons on one row.
            let columns = width >= 700.0;
            let label = |page| match page {
                #[cfg(not(target_arch = "wasm32"))]
                PreferencePage::Figure => self.t("Scale figure","比例人物"),
                PreferencePage::General => self.t("General", "常规"),
                PreferencePage::GroupEdit => self.t("Group editing", "组编辑"),
                PreferencePage::Save => self.t("Save and history", "保存与历史"),
                PreferencePage::Import => self.t("Import", "导入"),
            };
            let category = label(page);
            let tabs = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                ui.spacing_mut().interact_size.y = 41.0;
                // No shortcut column here.
                ui.spacing_mut().icon_spacing = 0.0;
                for tab in [
                    PreferencePage::General,
                    PreferencePage::GroupEdit,
                    PreferencePage::Save,
                    #[cfg(not(target_arch = "wasm32"))]
                    PreferencePage::Figure,
                    PreferencePage::Import,
                ] {
                    #[cfg(not(target_arch = "wasm32"))]
                    if !self.is_native() && tab == PreferencePage::Figure { continue; }
                    if self.is_native() && tab == PreferencePage::Import {
                        continue;
                    }
                    let response = chrome::menu_row(ui, label(tab), "", tab == page, true);
                    #[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
                    if tab == PreferencePage::Figure {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-figure-tab"),response.rect.center()));
                    }
                    #[cfg(feature = "qa-benchmark")]
                    if tab == PreferencePage::Save {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("qa-save-tab"), response.rect.center())
                        });
                    }
                    if response.clicked() {
                        page = tab;
                        if !columns {
                            ui.close();
                        }
                    }
                }
                // These open separate dialogs rather than switching the page.
                ui.add_space(14.0);
                for (label, action) in [
                    (self.t("Units", "单位"), Action::DocumentUnits),
                    (self.t("Shortcuts", "快捷键"), Action::Shortcuts),
                    #[cfg(windows)]
                    (self.t("3D mouse", "三维鼠标"), Action::SpaceMouse),
                ] {
                    if !action.visible(self){continue;}
                    if chrome::menu_row(ui, label, "", false, self.enabled(action, ctx)).clicked() {
                        navigate = Some(action);
                        if !columns {
                            ui.close();
                        }
                    }
                }
            };
            let mut categories = body;
            if columns {
                categories.set_width(176.0);
                body.min.x = categories.right() + 36.0;
                let mut column = ui.new_child(egui::UiBuilder::new().max_rect(categories));
                egui::ScrollArea::vertical()
                    .id_salt("preference-categories")
                    .auto_shrink([false, false])
                    .show(&mut column, tabs);
            } else {
                categories.set_height(38.0);
                body.min.y = categories.bottom() + 10.0;
                let mut picker = ui.new_child(egui::UiBuilder::new().max_rect(categories));
                chrome::combo_box("compact-preference-category")
                    .width(width)
                    .selected_text(category)
                    .show_ui(&mut picker, tabs);
            }
            let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body));
            panel.spacing_mut().item_spacing.y = 12.0;
            egui::ScrollArea::vertical()
                .id_salt(("preference-panel", page as u8))
                .auto_shrink([false, false])
                .min_scrolled_height(1.0)
                .show(&mut panel, |ui| {
                    ui.set_min_width(ui.available_width());
                    // Only General already has a full-height action in its heading row.
                    if page != PreferencePage::General {
                        ui.add_space(8.0);
                    }
                    match page {
                        #[cfg(not(target_arch = "wasm32"))]
                        PreferencePage::Figure => self.imports.figure.show(ui, self.chinese),
                        PreferencePage::General => {
                            self.general_preferences_panel(ui, &mut draft.navigation)
                        }
                        PreferencePage::Save => self.save_preferences_panel(ui, &mut draft.save),
                        PreferencePage::GroupEdit => {
                            self.group_preferences_panel(ui, &mut draft.group_edit)
                        }
                        PreferencePage::Import => {
                            ui.label(
                                RichText::new(self.t("Import defaults", "导入默认值"))
                                    .font(chrome::medium(19.0)),
                            );
                            self.import_units(
                                ui,
                                "obj_default",
                                self.t("Suggested OBJ unit", "OBJ 建议单位"),
                                &mut draft.obj_unit,
                            );
                            self.import_units(
                                ui,
                                "dxf_default",
                                self.t("Suggested DXF unit", "DXF 建议单位"),
                                &mut draft.dxf_unit,
                            );
                            super::document_preferences::preference_checkbox(
                                ui,
                                &mut draft.dxf_make_faces,
                                self.t(
                                    "Create faces from closed planar DXF outlines",
                                    "从 DXF 闭合平面轮廓生成面",
                                ),
                            );
                            ui.label(
                                RichText::new(self.t(
                                    "You can adjust these options for each file.",
                                    "导入时可以按文件调整这些选项。",
                                ))
                                .color(chrome::colors(ui).muted),
                            );
                        }
                    }
                });
            ui.add_space(10.);
            chrome::dialog_footer(ui, |ui| {
                let button = ui.add_enabled(
                    !self.busy,
                    chrome::dialog_primary(self.t("Save", "保存")),
                );
                #[cfg(feature = "qa-benchmark")]
                ctx.data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-save-preferences"), button.rect.center())
                });
                save = button.clicked();
                close |= ui
                    .add_enabled(
                        !self.busy,
                        chrome::dialog_secondary(self.t("Cancel", "取消"))
                            .min_size(Vec2::new(100.0, 40.0)),
                    )
                    .clicked();
            });
        });
        self.imports.page = page;
        if appearance(draft.navigation) != before {
            chrome::apply_appearance(ctx, draft.navigation);
        }
        if save {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                if let Err(e) = self.save_native_preferences(ctx, draft) {
                    self.error = Some(format!(
                        "{} {e}",
                        self.t("Could not save preferences.", "无法保存偏好设置。")
                    ));
                    self.imports.preferences = Some(draft);
                } else {
                    self.imports.figure = Default::default();
                }
                return;
            }
            let url = format!("{}{}", self.endpoint, PREFERENCES_ENDPOINT);
            self.import_request(ctx, api::json_request(url, json!(draft)), |result| {
                Event::PreferencesSaved(receive(result))
            });
            self.imports.preferences = Some(draft);
        } else if let Some(action) = navigate {
            self.run(ctx, action);
        } else if self.busy || (!close && !modal.should_close()) {
            self.imports.preferences = Some(draft);
        }
        if self.imports.preferences.is_none()
            && appearance(draft.navigation) != appearance(self.imports.navigation)
        {
            chrome::apply_appearance(ctx, self.imports.navigation);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.imports.preferences.is_none() {
            self.imports.figure = Default::default();
        }
    }

    pub(super) fn import_dialogs(&mut self, ctx: &Context) {
        self.import_preferences_dialog(ctx);
        if let Some((session, format, files)) = self.imports.staged.take()
            && self.session.as_ref() == Some(&session)
        {
            let mut close = false;
            let mut next = false;
            let mut add = false;
            let ready = files
                .iter()
                .filter(|file| extension(&file.name) == format.ext())
                .count()
                == 1;
            let modal = chrome::modal(ctx, "import_file_intake", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 440.));
                close = self.import_heading(ui, self.t("Import model", "导入模型"));
                ui.horizontal(|ui| {
                    ui.label(self.t("Selected files", "已选文件"));
                    ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                        add = ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(self.t("Add files…", "添加文件…")),
                            )
                            .clicked();
                    });
                });
                self.import_file_list(ui, files.iter().map(|file| file.name.as_str()));
                if !ready {
                    ui.colored_label(
                        chrome::colors(ui).warning,
                        self.t(
                            "Select one model file and its related assets.",
                            "请选择一个模型文件及关联素材。",
                        ),
                    );
                }
                chrome::dialog_actions(ui, |ui| {
                    next = ui
                        .add_enabled(
                            ready && !self.busy,
                            chrome::dialog_primary(self.t("Review options", "确认导入选项")),
                        )
                        .clicked();
                    close |= ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            });
            if next {
                self.busy = true;
                let _ = self
                    .imports
                    .events
                    .0
                    .send(Event::Collected(session, format, files));
                ctx.request_repaint();
            } else if !close && !modal.should_close() {
                self.imports.staged = Some((session, format, files));
                if add {
                    self.choose_import(ctx, format);
                }
            }
        }
        if let Some((format, mut draft)) = self.imports.confirm.take() {
            let mut confirm = false;
            let mut close = false;
            let modal = chrome::modal(ctx, "confirm_import", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 440.));
                close |= self.import_heading(ui, format.title(self));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 182.).clamp(66., 218.))
                    .show(ui, |ui| {
                        ui.add_space(6.);
                        ui.label(RichText::new(&draft.name).size(17.));
                        if self.imports.file_names.len() > 1 {
                            self.import_file_list(
                                ui,
                                self.imports.file_names.iter().map(String::as_str),
                            );
                        }
                        if format != Format::Glb {
                            let label = if format == Format::Dxf {
                                self.t("Drawing unit", "图纸单位")
                            } else {
                                self.t("Model unit", "模型单位")
                            };
                            self.import_units(ui, "import_unit", label, &mut draft.unit);
                        }
                        let hint = if format == Format::Glb {
                            self.t(
                                "GLB imports embedded assets with automatic scale detection.",
                                "GLB 导入嵌入资源，并自动判断模型比例。",
                            )
                        } else {
                            match draft.reason {
                            Reason::Header => self.t(
                                "The file declares a unit. You can choose a different one.",
                                "图纸声明了单位，可按需更改。",
                            ),
                            Reason::Geometry => self.t(
                                "Suggested from the size of the geometry.",
                                "根据几何尺寸给出的建议。",
                            ),
                            Reason::Preference => self.t(
                                "The file has no clear unit. The import preference is selected.",
                                "文件没有明确单位，已选中导入偏好中的单位。",
                            ),
                        }
                        };
                        ui.label(RichText::new(hint).color(chrome::colors(ui).muted));
                        if matches!(format, Format::Dxf) {
                            ui.checkbox(
                                &mut draft.make_faces,
                                self.t(
                                    "Create faces from closed planar outlines",
                                    "从闭合的平面轮廓生成面",
                                ),
                            );
                        }
                        if format == Format::Stl {
                            let modes = [
                                (
                                    Simplification::None,
                                    self.t("Keep all triangles", "保留所有三角面"),
                                ),
                                (
                                    Simplification::Principal,
                                    self.t(
                                        "Merge coplanar triangles on XY, XZ and YZ",
                                        "合并 XY、XZ 和 YZ 平面的共面三角形",
                                    ),
                                ),
                                (
                                    Simplification::All,
                                    self.t("Merge all coplanar surfaces", "合并所有共面表面"),
                                ),
                            ];
                            ui.label(self.t("Mesh simplification", "网格简化"));
                            chrome::combo_box("stl-simplification")
                                .width(ui.available_width())
                                .selected_text(
                                    modes
                                        .iter()
                                        .find(|(mode, _)| *mode == draft.simplify_mode)
                                        .unwrap()
                                        .1,
                                )
                                .show_ui(ui, |ui| {
                                    for (mode, label) in modes {
                                        chrome::combo_option(
                                            ui,
                                            &mut draft.simplify_mode,
                                            mode,
                                            label,
                                        );
                                    }
                                });
                        }
                    });
                chrome::dialog_footer(ui, |ui| {
                    confirm = ui
                        .add(chrome::dialog_primary(self.t("Import", "导入")))
                        .clicked();
                    close |= ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            });
            if confirm {
                let args = json!({"id": draft.id, "unit": draft.unit, "make_faces": draft.make_faces,
                           "simplify_mode": draft.simplify_mode});
                if let Some(url) = self.session_url("import-model") {
                    self.import_request(ctx, api::json_request(url, args), move |result| {
                        Event::Applied(format, Box::new(receive(result)))
                    });
                }
            } else if close || modal.should_close() {
                if let Some(url) = self.session_url("import-cancel") {
                    api::fetch(api::json_request(url, json!({"id": draft.id})), |_| {});
                }
            } else {
                self.imports.confirm = Some((format, draft));
            }
        }
        if let Some((title, error)) = self.imports.failure.take() {
            let modal = chrome::modal(ctx, "import_error", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 460.));
                let mut close = self.import_heading(ui, &title);
                ui.label(&error);
                chrome::dialog_footer(ui, |ui| {
                    close |= ui
                        .add(chrome::dialog_primary(self.t("Close", "关闭")))
                        .clicked();
                });
                close
            });
            if !modal.inner && !modal.should_close() {
                self.imports.failure = Some((title, error));
            }
        }
    }

    fn import_file_list<'a>(&self, ui: &mut Ui, names: impl IntoIterator<Item = &'a str>) {
        egui::ScrollArea::vertical()
            .id_salt("selected-import-files")
            .max_height(130.0)
            .show(ui, |ui| {
                for name in names {
                    let kind = match extension(name).as_str() {
                        "obj" | "dxf" => self.t("Model", "模型"),
                        "mtl" => self.t("Materials", "材质"),
                        _ => self.t("Texture", "贴图"),
                    };
                    super::inspector::field_row(ui, kind, |ui| {
                        ui.add(egui::Label::new(name).truncate())
                            .on_hover_text(name);
                    });
                }
            });
    }
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn preference_spacing_keeps_bilingual_controls_aligned() {
        use egui::{FullOutput, Pos2, RawInput, Rect, Shape};

        for chinese in [false, true] {
            let ctx = Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = Workbench::build(&cc, "native:".into()).unwrap();
            app.native = Some(Default::default());
            app.chinese = chinese;
            app.imports.navigation.interface_theme = chrome::InterfaceTheme::Light;
            app.imports.navigation.window_temperature_kelvin = chrome::NEUTRAL_TEMPERATURE;
            app.imports.navigation.sidebar_labels = true;
            app.open_import_preferences(&ctx);
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
            let mut time = 0.;
            for page in [PreferencePage::General, PreferencePage::GroupEdit, PreferencePage::Save] {
                app.imports.page = page;
                let mut frame = FullOutput::default();
                for _ in 0..3 {
                    time += 0.2;
                    let raw = RawInput { time: Some(time), screen_rect: Some(screen), ..Default::default() };
                    frame = ctx.run(raw, |ctx| app.import_dialogs(ctx));
                }
                let locate = |en: &str, zh: &str| {
                    let label = if chinese { zh } else { en };
                    let item = frame.shapes.iter().find(|s| {
                        matches!(&s.shape, Shape::Text(t) if t.galley.text() == label)
                    }).unwrap_or_else(|| panic!("missing {label}"));
                    let bounds = item.shape.visual_bounding_rect();
                    assert!(item.clip_rect.intersect(screen).expand(1.).contains_rect(bounds),
                        "{label} clipped at {bounds:?} by {:?}", item.clip_rect);
                    bounds
                };
                let save = locate("Save", "保存");
                let cancel = locate("Cancel", "取消");
                assert!(cancel.right() < save.left());
                if page == PreferencePage::General {
                    let light = locate("Light", "浅色");
                    let marker = chrome::context_colors(&ctx).marker;
                    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r)
                        if r.fill == marker && r.rect.x_range().contains(light.center().x)
                            && r.rect.bottom() < light.top() && r.rect.width() > light.width())));
                    let caption = locate("Window temperature", "窗口色温");
                    let value = locate("6000 K", "6000 K");
                    assert!((caption.center().y - value.center().y).abs() < 3.);
                    locate("Show toolbar labels", "显示工具栏文字");
                    assert!(locate("Reverse scroll zoom", "反转滚轮缩放方向").bottom() < save.top());
                } else if page == PreferencePage::GroupEdit {
                    let caption = locate("Outside the open group", "组外几何");
                    let field = locate("Fade", "淡化");
                    assert!(caption.right() + 8. <= field.left());
                    assert!((caption.center().y - field.center().y).abs() < 3.);
                } else {
                    let interval = locate("Save interval", "保存间隔");
                    let undo = locate("Undo steps", "撤销步数");
                    assert!((interval.left() - undo.left()).abs() <= 1.);
                }
            }
        }
    }

    fn file(name: &str, len: usize) -> PickedFile {
        PickedFile {
            name: name.into(),
            bytes: vec![0; len],
            path: None,
        }
    }

    #[test]
    fn cumulative_intake_limits_are_atomic_and_allow_replacement() {
        let mut staged = vec![file("wall.obj", 4)];
        assert!(stage_files(&mut staged, vec![file("wall.mtl", 3)], 6).is_err());
        assert_eq!(staged.len(), 1);
        stage_files(&mut staged, vec![file("wall.obj", 3), file("wall.mtl", 3)], 6).unwrap();
        assert_eq!(staged.len(), 2);
        assert!(stage_files(&mut staged, vec![file("wall.obj", 5)], 6).is_err());
        assert_eq!(staged[0].bytes.len(), 3);
        let many = (0..MAX_FILES).map(|i| file(&i.to_string(), 0)).collect();
        assert!(stage_files(&mut staged, many, 6).is_err());
        assert_eq!(staged.len(), 2);
    }

    #[test]
    fn a_late_import_cannot_release_another_sessions_busy_state() {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.session = Some("new".into());
        app.busy = true;
        let tx = &app.imports.events.0;
        tx.send(Event::Picked("old".into(), Format::Obj, Err("stale".into()))).unwrap();
        tx.send(Event::Collected("old".into(), Format::Obj, vec![file("wall.obj", 4)])).unwrap();
        app.poll_imports(&ctx);
        assert!(app.busy);
        assert!(app.imports.failure.is_none());
        assert!(app.imports.file_names.is_empty());
    }

    #[test]
    fn file_hover_uses_the_current_panel_and_distinguishes_invalid_files_without_opening() {
        use crate::viewport::NavigationPreferences;
        use egui::{HoveredFile, Pos2, RawInput, Rect, Shape};

        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 720.));
        let area = screen.shrink2(Vec2::new(30., 91.));
        let session = app.session.clone();
        for theme in [chrome::InterfaceTheme::Dark, chrome::InterfaceTheme::Light] {
            chrome::apply_appearance(
                &ctx,
                NavigationPreferences {
                    interface_theme: theme,
                    accent: chrome::Accent::Blue,
                    window_temperature_kelvin: 4500,
                    ..Default::default()
                },
            );
            for (file, invalid) in [("Plan.fm", false), ("Plan.txt", true)] {
                let raw = RawInput {
                    screen_rect: Some(screen),
                    hovered_files: vec![HoveredFile {
                        path: Some(file.into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                };
                let frame = ctx.run(raw, |ctx| app.accept_file_drop(ctx));
                let c = chrome::context_colors(&ctx);
                let [r, g, b, _] = c.panel.to_array();
                let veil = egui::Color32::from_rgba_unmultiplied(r, g, b, 244);
                let edge = if invalid { c.error } else { c.marker };
                let title = if invalid { c.error } else { c.ink };
                let shapes = &frame.shapes;
                assert!(shapes.iter().any(
                    |s| matches!(&s.shape, Shape::Rect(v) if v.rect == area && v.fill == veil)
                ));
                assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(v) if v.rect == area && v.stroke.color == edge)));
                assert!(
                    shapes
                        .iter()
                        .any(|s| matches!(&s.shape, Shape::Text(t) if t.fallback_color == title))
                );
                assert!(shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == file && t.fallback_color == c.muted)));
                assert!(!app.busy && app.imports.failure.is_none() && app.imports.staged.is_none());
                assert_eq!(app.session, session);
            }
        }
    }
}
