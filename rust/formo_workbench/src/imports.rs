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

const MAX_BUNDLE: u32 = 128 * 1024 * 1024;
const OBJ_EXTENSIONS: &[&str] = &[
    "obj", "mtl", "png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp", "tga",
];

#[derive(Clone, Copy)]
pub(super) enum Format {
    Obj,
    Dxf,
}

impl Format {
    fn ext(self) -> &'static str {
        match self {
            Self::Obj => "obj",
            Self::Dxf => "dxf",
        }
    }

    fn title(self, app: &Workbench) -> &'static str {
        match self {
            Self::Obj => app.t("Import OBJ", "导入 OBJ"),
            Self::Dxf => app.t("Import DXF", "导入 DXF"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Unit {
    Mm,
    Cm,
    M,
    In,
    Ft,
}

impl Unit {
    const ALL: [Self; 5] = [Self::Mm, Self::Cm, Self::M, Self::In, Self::Ft];

    fn label(self, app: &Workbench) -> &'static str {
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
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    Header,
    Geometry,
    Preference,
}

#[derive(Deserialize)]
struct Prepared {
    id: String,
    name: String,
    unit: Unit,
    reason: Reason,
    make_faces: bool,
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
    Picked(Format, Result<Vec<PickedFile>, String>),
    Preferences(Result<Preferences, String>),
    PreferencesSaved(Result<Preferences, String>),
    Prepared(Format, Result<Prepared, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Companions(Format, Prepared, CompanionSearch, Vec<PickedFile>),
    Applied(Format, Box<Result<Applied, String>>),
}

pub(super) struct Imports {
    events: (Sender<Event>, Receiver<Event>),
    preferences: Option<Preferences>,
    confirm: Option<(Format, Prepared)>,
    failure: Option<(String, String)>,
    notice: Option<(String, f64)>,
    #[cfg(not(target_arch = "wasm32"))]
    companion_search: Option<CompanionSearch>,
}

impl Default for Imports {
    fn default() -> Self {
        Self {
            events: mpsc::channel(),
            preferences: None,
            confirm: None,
            failure: None,
            notice: None,
            #[cfg(not(target_arch = "wasm32"))]
            companion_search: None,
        }
    }
}

impl Imports {
    pub(super) fn clear_notice(&mut self) {
        self.notice = None;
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
    if size > MAX_BUNDLE as usize || header.len() > 64 * 1024 || files.len() > 256 {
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
        self.imports.preferences.is_some()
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
        let url = format!("{}/api/import-preferences", self.endpoint);
        self.import_request(ctx, Request::get(url), |result| {
            Event::Preferences(receive(result))
        });
    }

    pub(super) fn choose_import(&mut self, ctx: &Context, format: Format) {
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
        };
        api::pick_assets(
            label,
            extensions,
            matches!(format, Format::Obj),
            Some(MAX_BUNDLE),
            move |result| {
                let _ = tx.send(Event::Picked(format, result));
                ctx.request_repaint();
            },
        );
    }

    fn import_error(&mut self, format: Option<Format>, error: String) {
        let title = match format {
            Some(Format::Obj) => self.t("OBJ import failed", "导入 OBJ 失败"),
            Some(Format::Dxf) => self.t("DXF import failed", "导入 DXF 失败"),
            None => self.t("Import preferences", "导入偏好设置"),
        };
        self.imports.failure = Some((title.to_owned(), error));
    }

    pub(super) fn poll_imports(&mut self, ctx: &Context) {
        while let Ok(event) = self.imports.events.1.try_recv() {
            self.busy = false;
            match event {
                Event::Picked(format, Ok(files)) if !files.is_empty() => {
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
                Event::Picked(_, Ok(_)) => {}
                Event::Picked(format, Err(error)) | Event::Prepared(format, Err(error)) => {
                    self.import_error(Some(format), error);
                }
                Event::Preferences(Ok(preferences)) => self.imports.preferences = Some(preferences),
                Event::PreferencesSaved(Ok(_)) => self.imports.preferences = None,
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
        ui.add_space(5.);
        ui.separator();
        close
    }

    fn import_preferences_dialog(&mut self, ctx: &Context) {
        let Some(mut draft) = self.imports.preferences.take() else {
            return;
        };
        let mut close = false;
        let mut save = false;
        let mut navigate = None;
        let modal = chrome::modal(ctx, "import_preferences", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 698.));
            close |= self.import_heading(ui, self.t("Preferences", "偏好设置"));
            let wide = ui.available_width() >= 522.;
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 182.).clamp(66., 258.))
                .show(ui, |ui| {
                    let layout = if wide {
                        Layout::left_to_right(egui::Align::Min)
                    } else {
                        Layout::top_down(egui::Align::Min)
                    };
                    let size = Vec2::new(ui.available_width(), if wide { 245. } else { 0. });
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        let tabs = |ui: &mut Ui| {
                            chrome::menu_row(ui, self.t("Import", "导入"), "", true, true);
                            for (label, action) in [
                                (self.t("Units", "单位"), Action::DocumentUnits),
                                (self.t("Shortcuts", "快捷键"), Action::Shortcuts),
                            ] {
                                if chrome::menu_row(ui, label, "", false, self.enabled(action, ctx))
                                    .clicked()
                                {
                                    navigate = Some(action);
                                }
                            }
                        };
                        if wide {
                            ui.allocate_ui_with_layout(
                                Vec2::new(138., 245.),
                                Layout::top_down(egui::Align::Min),
                                tabs,
                            );
                            ui.separator();
                        } else {
                            ui.horizontal_wrapped(tabs);
                        }
                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            ui.add_space(7.);
                            ui.label(
                                RichText::new(self.t("Import defaults", "导入默认值"))
                                    .size(19.)
                                    .strong(),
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
                            ui.checkbox(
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
                                .color(chrome::MUTED),
                            );
                        });
                    });
                });
            chrome::dialog_footer(ui, |ui| {
                save = ui
                    .add_enabled(!self.busy, chrome::dialog_primary(self.t("Save", "保存")))
                    .clicked();
                close |= ui
                    .add_enabled(
                        !self.busy,
                        chrome::dialog_secondary(self.t("Cancel", "取消")),
                    )
                    .clicked();
            });
        });
        if save {
            let url = format!("{}/api/import-preferences", self.endpoint);
            self.import_request(ctx, api::json_request(url, json!(draft)), |result| {
                Event::PreferencesSaved(receive(result))
            });
            self.imports.preferences = Some(draft);
        } else if let Some(action) = navigate {
            self.run(ctx, action);
        } else if self.busy || (!close && !modal.should_close()) {
            self.imports.preferences = Some(draft);
        }
    }

    pub(super) fn import_dialogs(&mut self, ctx: &Context) {
        self.import_preferences_dialog(ctx);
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
                        let label = match format {
                            Format::Obj => self.t("Model unit", "模型单位"),
                            Format::Dxf => self.t("Drawing unit", "图纸单位"),
                        };
                        self.import_units(ui, "import_unit", label, &mut draft.unit);
                        let hint = match draft.reason {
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
                        };
                        ui.label(RichText::new(hint).color(chrome::MUTED));
                        if matches!(format, Format::Dxf) {
                            ui.checkbox(
                                &mut draft.make_faces,
                                self.t(
                                    "Create faces from closed planar outlines",
                                    "从闭合的平面轮廓生成面",
                                ),
                            );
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
                let args =
                    json!({"id": draft.id, "unit": draft.unit, "make_faces": draft.make_faces});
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
}
