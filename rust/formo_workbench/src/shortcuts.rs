use std::{collections::BTreeMap, path::PathBuf, sync::mpsc};

use eframe::egui::{
    self, Context, Key, KeyboardShortcut, Modifiers, RichText, Ui, Vec2, os::OperatingSystem,
};
use serde::{Deserialize, Serialize};

use super::{Action, Dialog, Workbench, actions};
use crate::{api, chrome};

const FORMAT: &str = "formo-workbench-shortcuts";
const PREFS: &str = "shortcuts.json";
const MAX_BYTES: usize = 64 * 1024;
type Bindings = Vec<(Action, Vec<KeyboardShortcut>)>;

#[derive(Deserialize, Serialize)]
struct ShortcutFile {
    format: String,
    version: u8,
    shortcuts: BTreeMap<String, Vec<String>>,
}

enum FileEvent {
    Imported(Result<Option<api::PickedFile>, String>),
    Exported(Result<Option<PathBuf>, String>),
}

struct Conflict {
    action: Action,
    keys: Vec<KeyboardShortcut>,
    incumbent: Action,
}

pub(super) struct Shortcuts {
    bindings: Bindings,
    query: String,
    selected: Option<Action>,
    capturing: bool,
    attempted: Option<KeyboardShortcut>,
    conflict: Option<Conflict>,
    message: Option<(String, bool)>,
    focus_search: bool,
    restore_all: bool,
    file_pending: bool,
    events: (mpsc::Sender<FileEvent>, mpsc::Receiver<FileEvent>),
}

fn defaults(action: Action) -> Vec<KeyboardShortcut> {
    let mut keys: Vec<_> = action.default_shortcut().into_iter().collect();
    match action {
        Action::FitModel => keys.push(KeyboardShortcut::new(Modifiers::SHIFT, Key::Z)),
        Action::Redo => keys.push(KeyboardShortcut::new(Modifiers::COMMAND, Key::Y)),
        _ => (),
    }
    keys
}

fn factory_bindings() -> Bindings {
    actions::actions()
        .map(|action| (action, defaults(action)))
        .collect()
}

fn physical(modifiers: Modifiers, os: OperatingSystem) -> [bool; 4] {
    let mac = os == OperatingSystem::Mac;
    [
        modifiers.alt,
        modifiers.ctrl || (!mac && modifiers.command),
        modifiers.shift,
        modifiers.mac_cmd || (mac && modifiers.command),
    ]
}

fn same(a: KeyboardShortcut, b: KeyboardShortcut, os: OperatingSystem) -> bool {
    a.logical_key == b.logical_key && physical(a.modifiers, os) == physical(b.modifiers, os)
}

fn portable(key: KeyboardShortcut) -> String {
    let mut parts = Vec::new();
    let mods = key.modifiers;
    for (enabled, label) in [
        (mods.command, "Primary"),
        (mods.ctrl, "Ctrl"),
        (mods.mac_cmd, "Meta"),
        (mods.alt, "Alt"),
        (mods.shift, "Shift"),
    ] {
        if enabled {
            parts.push(label);
        }
    }
    parts.push(key.logical_key.name());
    parts.join("+")
}

fn parse(value: &str) -> Option<KeyboardShortcut> {
    let mut parts = value.split('+');
    let key = Key::from_name(parts.next_back()?)?;
    let mut modifiers = Modifiers::NONE;
    for part in parts {
        modifiers |= match part {
            "Primary" => Modifiers::COMMAND,
            "Ctrl" => Modifiers::CTRL,
            "Alt" => Modifiers::ALT,
            "Shift" => Modifiers::SHIFT,
            "Meta" => Modifiers::MAC_CMD,
            _ => return None,
        };
    }
    Some(KeyboardShortcut::new(modifiers, key))
}

fn reserved(
    shortcut: KeyboardShortcut,
    os: OperatingSystem,
) -> Option<(&'static str, &'static str)> {
    let [alt, ctrl, _, meta] = physical(shortcut.modifiers, os);
    let plain = !alt && !ctrl && !meta;
    match shortcut.logical_key {
        Key::Escape | Key::Enter | Key::Backspace | Key::Tab => Some((
            "Reserved for editing or confirming the current tool.",
            "该键用于编辑或确认当前工具。",
        )),
        Key::ArrowRight if plain => Some((
            "Reserved for X-axis lock while drawing.",
            "该键用于绘制时锁定 X 轴。",
        )),
        Key::ArrowLeft if plain => Some((
            "Reserved for Y-axis lock while drawing.",
            "该键用于绘制时锁定 Y 轴。",
        )),
        Key::ArrowUp if plain => Some((
            "Reserved for Z-axis lock while drawing.",
            "该键用于绘制时锁定 Z 轴。",
        )),
        Key::ArrowDown if plain => Some((
            "Reserved for axis locks while drawing.",
            "该键用于绘制时锁定坐标轴。",
        )),
        Key::Num0
        | Key::Num1
        | Key::Num2
        | Key::Num3
        | Key::Num4
        | Key::Num5
        | Key::Num6
        | Key::Num7
        | Key::Num8
        | Key::Num9
        | Key::Plus
        | Key::Minus
        | Key::Period
        | Key::Comma
        | Key::Semicolon
        | Key::Slash
        | Key::Quote
        | Key::Colon
            if plain =>
        {
            Some((
                "Reserved for entering measurements.",
                "该键用于输入测量值。",
            ))
        }
        _ => None,
    }
}

fn key_from_event(
    event: &egui::Event,
    os: OperatingSystem,
    capture: bool,
) -> Option<KeyboardShortcut> {
    let egui::Event::Key {
        key,
        modifiers,
        physical_key,
        pressed,
        repeat,
        ..
    } = *event
    else {
        return None;
    };
    // On desktop the integration turns these key-downs into clipboard events,
    // even for combinations without any system clipboard text to paste.
    let native_clipboard = !cfg!(target_arch = "wasm32")
        && (matches!(key, Key::Copy | Key::Cut | Key::Paste)
            || (modifiers.command && matches!(key, Key::C | Key::V | Key::X))
            || (os == OperatingSystem::Windows
                && ((modifiers.shift && matches!(key, Key::Delete | Key::Insert))
                    || (modifiers.ctrl && key == Key::Insert))));
    if native_clipboard == pressed || (capture && repeat) {
        return None;
    }
    let key = if modifiers.shift
        && matches!(
            key,
            Key::Colon
                | Key::Questionmark
                | Key::Exclamationmark
                | Key::OpenBracket
                | Key::CloseBracket
                | Key::Plus
                | Key::Minus
                | Key::Equals
                | Key::Quote
                | Key::Comma
                | Key::Period
                | Key::Semicolon
                | Key::Slash
        ) {
        physical_key
            .filter(|digit| (Key::Num0..=Key::Num9).contains(digit))
            .unwrap_or(key)
    } else {
        key
    };
    let mut mods = modifiers;
    if mods.command {
        if os == OperatingSystem::Mac {
            mods.mac_cmd = false;
        } else {
            mods.ctrl = false;
        }
    }
    Some(KeyboardShortcut::new(mods, key))
}

fn export(bindings: &Bindings) -> Result<Vec<u8>, String> {
    let shortcuts = bindings
        .iter()
        .map(|(action, keys)| {
            (
                format!("{action:?}"),
                keys.iter().copied().map(portable).collect(),
            )
        })
        .collect();
    let bytes = serde_json::to_vec_pretty(&ShortcutFile {
        format: FORMAT.into(),
        version: 1,
        shortcuts,
    })
    .map_err(|error| error.to_string())?;
    // A compact partial import can expand when merged with defaults and
    // formatted. Do not overwrite settings with a file we cannot reload.
    if bytes.len() > MAX_BYTES {
        return Err("The keyboard shortcuts file is too large.".into());
    }
    Ok(bytes)
}

fn import(
    bindings: &Bindings,
    bytes: &[u8],
    os: OperatingSystem,
) -> Result<(Bindings, usize), String> {
    if bytes.len() > MAX_BYTES {
        return Err("The keyboard shortcuts file is too large.".into());
    }
    let file: ShortcutFile = serde_json::from_slice(bytes)
        .map_err(|_| "Choose a FORMO Workbench keyboard shortcuts file.".to_owned())?;
    if file.format != FORMAT || file.version != 1 {
        return Err("Choose a supported FORMO Workbench keyboard shortcuts file.".into());
    }
    let mut next = bindings.clone();
    let mut changes = Vec::new();
    for (action, _) in bindings {
        let Some(values) = file.shortcuts.get(&format!("{action:?}")) else {
            continue;
        };
        let keys = values
            .iter()
            .map(|value| parse(value).ok_or_else(|| format!("Unknown shortcut {value}.")))
            .collect::<Result<Vec<_>, _>>()?;
        for key in &keys {
            if reserved(*key, os).is_some() && !defaults(*action).contains(key) {
                return Err(format!(
                    "{} is reserved for modeling tools.",
                    portable(*key)
                ));
            }
        }
        changes.push((*action, keys));
    }
    if changes.is_empty() {
        return Err("This file contains no shortcuts for commands in this workbench.".into());
    }
    for (action, keys) in &changes {
        assign(&mut next, *action, keys.clone(), os);
    }
    Ok((next, changes.len()))
}

fn assign(
    bindings: &mut Bindings,
    action: Action,
    keys: Vec<KeyboardShortcut>,
    os: OperatingSystem,
) {
    for (candidate, current) in bindings {
        if *candidate == action {
            current.clone_from(&keys);
        } else {
            current.retain(|key| !keys.iter().any(|new| same(*key, *new, os)));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_settings() -> Option<Vec<u8>> {
    let data = super::project_store::data_folder().ok()?;
    std::fs::read(data.join(PREFS)).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn write_settings(bytes: &[u8]) -> Result<(), String> {
    let result = || {
        let data = super::project_store::data_folder()?;
        std::fs::create_dir_all(&data)?;
        api::write_model(&data.join(PREFS), bytes)
    };
    result().map_err(|error| error.to_string())
}

#[cfg(target_arch = "wasm32")]
fn read_settings() -> Option<Vec<u8>> {
    web_sys::window()?
        .local_storage()
        .ok()??
        .get_item(PREFS)
        .ok()
        .flatten()
        .map(String::into_bytes)
}

#[cfg(target_arch = "wasm32")]
fn write_settings(bytes: &[u8]) -> Result<(), String> {
    let storage = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .ok_or_else(|| "Browser storage is unavailable.".to_owned())?;
    let value = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    storage
        .set_item(PREFS, value)
        .map_err(|_| "Could not save shortcuts in browser storage.".to_owned())
}

impl Shortcuts {
    pub(super) fn load(os: OperatingSystem) -> Self {
        let defaults = factory_bindings();
        let bindings = read_settings()
            .and_then(|bytes| import(&defaults, &bytes, os).ok())
            .map_or(defaults, |(bindings, _)| bindings);
        Self {
            bindings,
            query: String::new(),
            selected: None,
            capturing: false,
            attempted: None,
            conflict: None,
            message: None,
            focus_search: false,
            restore_all: false,
            file_pending: false,
            events: mpsc::channel(),
        }
    }

    pub(super) fn open(&mut self) {
        self.query.clear();
        self.selected = None;
        self.clear_capture();
        self.focus_search = true;
    }

    fn clear_capture(&mut self) {
        self.capturing = false;
        self.attempted = None;
        self.conflict = None;
        self.message = None;
        self.restore_all = false;
    }

    fn keys(&self, wanted: Action) -> &[KeyboardShortcut] {
        self.bindings
            .iter()
            .find(|(action, _)| *action == wanted)
            .map_or(&[], |(_, keys)| keys.as_slice())
    }

    pub(super) fn label(&self, action: Action, ctx: &Context) -> String {
        self.keys(action)
            .iter()
            .map(|key| ctx.format_shortcut(key))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub(super) fn consume(
        &self,
        input: &mut egui::InputState,
        os: OperatingSystem,
        accepts: impl Fn(Action) -> bool,
    ) -> Option<Action> {
        if !input.focused {
            return None;
        }
        let (index, action) = input.events.iter().enumerate().find_map(|(index, event)| {
            let incoming = key_from_event(event, os, false)?;
            self.bindings
                .iter()
                .find(|(action, keys)| {
                    accepts(*action) && keys.iter().any(|key| same(*key, incoming, os))
                })
                .map(|(action, _)| (index, *action))
        })?;
        input.events.remove(index);
        Some(action)
    }

    pub(super) fn consume_search(&self, ctx: &Context, editing_text: bool) -> bool {
        let os = ctx.os();
        if !editing_text {
            return ctx
                .input_mut(|input| self.consume(input, os, |action| action == Action::Search))
                .is_some();
        }
        // F3 retains the established command-search behavior inside text fields.
        self.keys(Action::Search)
            .contains(&KeyboardShortcut::new(Modifiers::NONE, Key::F3))
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F3))
    }

    fn save(&mut self, bindings: Bindings) -> Result<(), String> {
        write_settings(&export(&bindings)?)?;
        self.bindings = bindings;
        Ok(())
    }

    fn set(
        &mut self,
        action: Action,
        keys: Vec<KeyboardShortcut>,
        os: OperatingSystem,
        replace: bool,
    ) {
        self.conflict = None;
        self.message = None;
        if !replace
            && let Some((incumbent, _)) = self.bindings.iter().find(|(other, old)| {
                *other != action
                    && old
                        .iter()
                        .any(|old| keys.iter().any(|new| same(*old, *new, os)))
            })
        {
            self.conflict = Some(Conflict {
                action,
                keys,
                incumbent: *incumbent,
            });
            return;
        }
        let mut next = self.bindings.clone();
        assign(&mut next, action, keys, os);
        if let Err(error) = self.save(next) {
            self.message = Some((error, true));
        } else {
            self.attempted = None;
        }
    }

    fn receive_file(&self, ctx: &Context) -> impl FnOnce(FileEvent) + Send + 'static {
        let tx = self.events.0.clone();
        let ctx = ctx.clone();
        move |event| {
            if tx.send(event).is_ok() {
                ctx.request_repaint();
            }
        }
    }
}

impl Workbench {
    pub(super) fn poll_shortcuts(&mut self, ctx: &Context) {
        let Ok(event) = self.shortcuts.events.1.try_recv() else {
            return;
        };
        self.shortcuts.file_pending = false;
        let result = match event {
            FileEvent::Imported(result) => result.and_then(|file| {
                let Some(file) = file else { return Ok(None) };
                let (bindings, count) = import(&self.shortcuts.bindings, &file.bytes, ctx.os())?;
                self.shortcuts.save(bindings)?;
                Ok(Some(if self.chinese {
                    format!("已导入 {count} 项快捷键。")
                } else {
                    format!("Imported shortcuts for {count} commands.")
                }))
            }),
            FileEvent::Exported(result) => result.map(|saved| {
                saved.map(|_| {
                    self.t("Shortcut file exported.", "快捷键文件已导出。")
                        .to_owned()
                })
            }),
        };
        self.shortcuts.message = match result {
            Ok(message) => message.map(|text| (text, false)),
            Err(error) => Some((error, true)),
        };
    }

    pub(super) fn capture_shortcut(&mut self, ctx: &Context) {
        if !self.shortcuts.capturing || !matches!(self.dialog, Some(Dialog::Shortcuts)) {
            return;
        }
        let os = ctx.os();
        let captured = ctx.input_mut(|input| {
            let (index, key) = input
                .events
                .iter()
                .enumerate()
                .find_map(|(i, event)| key_from_event(event, os, true).map(|key| (i, key)))?;
            input.events.remove(index);
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Text(_)));
            Some(key)
        });
        let (Some(key), Some(action)) = (captured, self.shortcuts.selected) else {
            return;
        };
        self.shortcuts.clear_capture();
        if key.logical_key == Key::Escape {
            return;
        }
        self.shortcuts.attempted = Some(key);
        if let Some((en, zh)) = reserved(key, os) {
            self.shortcuts.message = Some((self.t(en, zh).into(), true));
        } else {
            self.shortcuts.set(action, vec![key], os, false);
        }
        ctx.request_repaint();
    }

    pub(super) fn shortcut_editor(&mut self, ui: &mut Ui, finished: &mut bool) {
        let ctx = ui.ctx().clone();
        let os = ctx.os();
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        ui.set_width(chrome::dialog_width(&ctx, 774.0));
        ui.horizontal(|ui| {
            chrome::dialog_title(ui, t("Keyboard Shortcuts", "键盘快捷键"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(icon) = self.icons.image("window_close", 16.0) {
                    let close_label = t("Close", "关闭");
                    let response = ui.add(
                        egui::Button::image(icon.alt_text(close_label)).frame_when_inactive(false),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, close_label)
                    });
                    *finished |= response.on_hover_text(close_label).clicked();
                }
            });
        });
        let search = ui.add(chrome::dialog_input(
            egui::TextEdit::singleline(&mut self.shortcuts.query)
                .hint_text(t("Search actions or keys…", "搜索命令或快捷键…")),
        ));
        if std::mem::take(&mut self.shortcuts.focus_search) {
            search.request_focus();
        }
        let query = self.shortcuts.query.trim().to_lowercase();
        let mut rows: Vec<_> = actions::actions()
            .filter(|action| action.visible(self))
            .filter_map(|action| {
                let (en, zh) = action.labels(self);
                let label = self.t(en, zh);
                let category = action.category(self);
                let shortcut = self.shortcuts.label(action, &ctx);
                let haystack = format!("{en} {zh} {category} {shortcut}").to_lowercase();
                query
                    .split_whitespace()
                    .all(|word| haystack.contains(word))
                    .then_some((action, label, category, shortcut))
            })
            .collect();
        rows.sort_by_cached_key(|(_, label, _, _)| label.to_lowercase());
        if self
            .shortcuts
            .selected
            .is_none_or(|selected| !rows.iter().any(|(action, ..)| *action == selected))
        {
            self.shortcuts.selected = rows.first().map(|row| row.0);
            self.shortcuts.clear_capture();
        }
        ui.add_space(4.0);
        shortcut_row(
            ui,
            [
                t("Action", "命令"),
                t("Menu", "菜单"),
                t("Shortcut", "快捷键"),
            ],
            None,
            false,
        );
        egui::ScrollArea::vertical()
            .id_salt("shortcut_rows")
            .auto_shrink([false, false])
            .max_height(
                ((ctx.content_rect().height() - 318.0) / 42.0)
                    .floor()
                    .clamp(2.0, 6.0)
                    * 42.0,
            )
            .show(ui, |ui| {
                if rows.is_empty() {
                    ui.label(
                        RichText::new(t("No matching actions.", "没有匹配的命令。"))
                            .color(chrome::colors(ui).muted),
                    );
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                for (action, label, category, shortcut) in rows {
                    let selected = self.shortcuts.selected == Some(action);
                    if shortcut_row(ui, [label, category, &shortcut], Some(action), selected) {
                        self.shortcuts.selected = Some(action);
                        self.shortcuts.clear_capture();
                    }
                }
            });
        let selected = self.shortcuts.selected;
        ui.add_enabled_ui(selected.is_some(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("New shortcut", "新快捷键"));
                let label = if self.shortcuts.capturing {
                    t("Press keys…", "按下按键…").to_owned()
                } else if let Some(key) = self.shortcuts.attempted {
                    ctx.format_shortcut(&key)
                } else {
                    let current = selected
                        .map_or_else(String::new, |action| self.shortcuts.label(action, &ctx));
                    if current.is_empty() {
                        t("Record shortcut", "录入快捷键").into()
                    } else {
                        current
                    }
                };
                if ui
                    .add(egui::Button::new(label).min_size(Vec2::new(145.0, 36.0)))
                    .clicked()
                {
                    self.shortcuts.clear_capture();
                    self.shortcuts.capturing = true;
                    search.surrender_focus();
                }
                if let Some(action) = selected {
                    if ui
                        .add(chrome::dialog_secondary(t("Clear", "清除")))
                        .clicked()
                    {
                        self.shortcuts.clear_capture();
                        self.shortcuts.set(action, Vec::new(), os, false);
                    }
                    if ui
                        .add(chrome::dialog_secondary(t("Restore default", "恢复默认")))
                        .clicked()
                    {
                        self.shortcuts.clear_capture();
                        self.shortcuts.set(action, defaults(action), os, false);
                    }
                }
            });
        });
        if let Some(conflict) = &self.shortcuts.conflict {
            let label = conflict.incumbent.label(self);
            let message = if chinese {
                format!("此快捷键已分配给「{label}」。")
            } else {
                format!("This shortcut is assigned to {label}.")
            };
            ui.label(RichText::new(message).color(chrome::colors(ui).marker));
            ui.horizontal(|ui| {
                if ui.button(t("Replace assignment", "替换分配")).clicked()
                    && let Some(conflict) = self.shortcuts.conflict.take()
                {
                    self.shortcuts.set(conflict.action, conflict.keys, os, true);
                }
                if ui
                    .add(chrome::dialog_secondary(t("Cancel", "取消")))
                    .clicked()
                {
                    self.shortcuts.clear_capture();
                }
            });
        } else if let Some((message, error)) = &self.shortcuts.message {
            let color = if *error {
                chrome::colors(ui).marker
            } else {
                chrome::colors(ui).muted
            };
            ui.label(RichText::new(message).color(color));
        }
        if self.shortcuts.restore_all {
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Restore all factory shortcuts?", "恢复全部出厂快捷键？"));
                if ui.button(t("Restore all", "全部恢复")).clicked() {
                    self.shortcuts.clear_capture();
                    if let Err(error) = self.shortcuts.save(factory_bindings()) {
                        self.shortcuts.message = Some((error, true));
                    }
                }
                if ui.button(t("Cancel", "取消")).clicked() {
                    self.shortcuts.restore_all = false;
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            let busy = self.shortcuts.file_pending;
            if ui
                .add_enabled(!busy, chrome::dialog_secondary(t("Import…", "导入…")))
                .clicked()
            {
                let receive = self.shortcuts.receive_file(&ctx);
                self.shortcuts.file_pending = true;
                api::pick_bytes("Keyboard shortcuts", &["json"], move |result| {
                    receive(FileEvent::Imported(result))
                });
            }
            if ui
                .add_enabled(!busy, chrome::dialog_secondary(t("Export…", "导出…")))
                .clicked()
            {
                match export(&self.shortcuts.bindings) {
                    Ok(bytes) => {
                        let receive = self.shortcuts.receive_file(&ctx);
                        self.shortcuts.file_pending = true;
                        api::save_artifact(
                            "formo-shortcuts.json".into(),
                            None,
                            "Keyboard shortcuts",
                            "json",
                            bytes,
                            self.export_protected_paths(),
                            move |result| receive(FileEvent::Exported(result)),
                        );
                    }
                    Err(error) => self.shortcuts.message = Some((error, true)),
                }
            }
            if ui
                .add(chrome::dialog_secondary(t("Restore all…", "全部恢复…")))
                .clicked()
            {
                self.shortcuts.restore_all = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                *finished |= ui
                    .add(egui::Button::new(t("Done", "完成")).min_size(Vec2::new(80.0, 36.0)))
                    .clicked();
            });
        });
    }
}

fn shortcut_row(ui: &mut Ui, labels: [&str; 3], action: Option<Action>, selected: bool) -> bool {
    let header = action.is_none();
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), if header { 28.0 } else { 42.0 }),
        if header {
            egui::Sense::hover()
        } else {
            egui::Sense::click()
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            !header,
            selected,
            labels.join(" "),
        )
    });
    let painter = ui.painter();
    if selected {
        chrome::accent(painter, rect);
    } else if !header && (response.hovered() || response.has_focus()) {
        painter.rect_filled(rect, 0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    painter.hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0_f32, chrome::colors(ui).line),
    );
    let columns = [0.0, 0.46, 0.75, 1.0].map(|fraction| rect.left() + fraction * rect.width());
    let (color, size) = if header {
        (chrome::colors(ui).muted, 14.0)
    } else {
        (chrome::colors(ui).ink, 16.0)
    };
    for (index, label) in labels.into_iter().enumerate() {
        let cell = egui::Rect::from_x_y_ranges(columns[index]..=columns[index + 1], rect.y_range());
        painter
            .with_clip_rect(cell.shrink2(Vec2::new(2.0, 0.0)))
            .text(
                cell.left_center() + Vec2::new(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(size),
                color,
            );
    }
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Tool;
    use crate::viewport::CubeFace;

    #[test]
    fn qt_tool_and_view_keys_are_unambiguous() {
        let bindings = factory_bindings();
        let ctrl = Modifiers::COMMAND;
        let shift = Modifiers::SHIFT;
        let plain = Modifiers::NONE;
        let check = |mods, key, expected| {
            let shortcut = KeyboardShortcut::new(mods, key);
            let actions: Vec<_> = bindings.iter()
                .filter(|(_, keys)| keys.iter().any(|k| same(*k, shortcut, OperatingSystem::Windows)))
                .map(|(action, _)| *action)
                .collect();
            assert_eq!(actions, [expected], "{}", portable(shortcut));
        };
        check(plain, Key::G, Action::MakeComponent);
        check(ctrl, Key::G, Action::MakeGroup);
        check(ctrl | shift, Key::G, Action::Explode);
        check(plain, Key::P, Action::Tool(Tool::Extrude));
        check(shift, Key::P, Action::ToggleProjection);
        check(plain, Key::H, Action::Tool(Tool::Pan));
        check(shift, Key::H, Action::Tool(Tool::Protractor));
        check(shift, Key::N, Action::North);
        check(ctrl | Modifiers::ALT, Key::Z, Action::FitSelection);
        #[cfg(not(target_arch = "wasm32"))]
        {
            check(ctrl, Key::T, Action::SelectNone);
            check(ctrl, Key::H, Action::Hide);
            check(ctrl, Key::Num1, Action::Standard(CubeFace::Top));
            check(ctrl, Key::Num2, Action::Standard(CubeFace::Front));
            check(ctrl, Key::Num3, Action::Standard(CubeFace::Right));
            check(ctrl, Key::Num4, Action::Isometric);
            check(ctrl, Key::Num5, Action::Standard(CubeFace::Back));
            check(ctrl, Key::Num6, Action::Standard(CubeFace::Left));
            check(ctrl, Key::Num7, Action::Standard(CubeFace::Bottom));
        }
        #[cfg(target_arch = "wasm32")]
        {
            assert!(defaults(Action::SelectNone).is_empty());
            assert!(defaults(Action::Hide).is_empty());
            assert!(defaults(Action::Isometric).is_empty());
            for side in CubeFace::ALL {
                assert!(defaults(Action::Standard(side)).is_empty());
            }
        }
    }

    #[test]
    fn saved_group_and_projection_bindings_override_new_defaults() {
        let windows = OperatingSystem::Windows;
        let mut custom = factory_bindings();
        let g = KeyboardShortcut::new(Modifiers::NONE, Key::G);
        assign(&mut custom, Action::MakeGroup, vec![g], windows);
        let p = KeyboardShortcut::new(Modifiers::SHIFT, Key::P);
        assign(&mut custom, Action::Parallel, vec![p], windows);
        custom.retain(|(a, _)| !matches!(a, Action::Isometric | Action::ToggleProjection));
        let bytes = export(&custom).unwrap();
        let (restored, _) = import(&factory_bindings(), &bytes, windows).unwrap();
        for (action, keys) in custom {
            assert!(restored.contains(&(action, keys)));
        }
        assert!(restored.contains(&(Action::ToggleProjection, Vec::new())));
    }

    #[test]
    fn reassignment_replaces_the_other_binding_and_survives_serialization() {
        let windows = OperatingSystem::Windows;
        let mut bindings = factory_bindings();
        let key = KeyboardShortcut::new(Modifiers::NONE, Key::L);
        assign(&mut bindings, Action::Tool(Tool::Move), vec![key], windows);
        let (restored, _) =
            import(&factory_bindings(), &export(&bindings).unwrap(), windows).unwrap();
        assert_eq!(restored, bindings);
        assert!(
            restored
                .iter()
                .any(|(action, keys)| *action == Action::Tool(Tool::Line) && keys.is_empty())
        );
        assert!(
            restored
                .iter()
                .any(|(action, keys)| *action == Action::Tool(Tool::Move) && keys == &[key])
        );
        assert!(
            reserved(
                KeyboardShortcut::new(Modifiers::NONE, Key::ArrowRight),
                windows
            )
            .is_some()
        );
    }

    #[test]
    fn compact_import_cannot_produce_unreadable_saved_shortcuts() {
        let compact = serde_json::to_vec(&serde_json::json!({
            "format": FORMAT,
            "version": 1,
            "shortcuts": {"MakeGroup": vec!["G"; 10_000]},
        }))
        .unwrap();
        assert!(compact.len() < MAX_BYTES);
        let (next, _) = import(&factory_bindings(), &compact, OperatingSystem::Windows).unwrap();
        assert!(export(&next).is_err());
    }

    #[test]
    fn bindings_consume_only_the_exact_modifiers() {
        let windows = OperatingSystem::Windows;
        let shortcuts = Shortcuts {
            bindings: factory_bindings(),
            ..Shortcuts::load(windows)
        };
        let event = |modifiers| egui::Event::Key {
            key: Key::Z,
            physical_key: Some(Key::Z),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let mut input = egui::InputState::default();
        input.focused = true;
        for (modifiers, expected) in [
            (Modifiers::NONE, Action::Tool(Tool::Zoom)),
            (Modifiers::SHIFT, Action::FitModel),
            (Modifiers::CTRL | Modifiers::COMMAND, Action::Undo),
            (
                Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT,
                Action::Redo,
            ),
        ] {
            input.events.push(event(modifiers));
            assert_eq!(
                shortcuts.consume(&mut input, windows, |_| true),
                Some(expected)
            );
            assert!(input.events.is_empty());
        }
    }

    #[test]
    fn keypad_navigation_does_not_turn_into_a_digit() {
        let windows = OperatingSystem::Windows;
        let arrow = egui::Event::Key {
            key: Key::ArrowRight,
            physical_key: Some(Key::Num6),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let key = key_from_event(&arrow, windows, true).unwrap();
        assert_eq!(key.logical_key, Key::ArrowRight);
        assert_eq!(
            reserved(key, windows).unwrap().0,
            "Reserved for X-axis lock while drawing."
        );
    }
}
