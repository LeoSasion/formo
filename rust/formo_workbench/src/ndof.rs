use std::{collections::BTreeMap, sync::mpsc};

use eframe::egui::{self, Align, Context, Layout, Rect, RichText, Ui, Vec2};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Action, Workbench};
use crate::{
    api::{self, Request},
    chrome,
    ndof_input::{Axes, Input, RawInput, Status, normalized},
    viewport::Viewport,
};

const AXES: [&str; 6] = ["right", "up", "forward", "tilt", "spin", "roll"];
const RESERVED: [&str; 6] = [
    "Original",
    "FreeCAD-style",
    "Custom",
    "原始设置",
    "FreeCAD 风格",
    "自定义",
];
const PROFILE_LIMIT: u32 = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Movement {
    PanX,
    PanY,
    Zoom,
    OrbitX,
    OrbitY,
    OrbitZ,
    Disabled,
}

impl Movement {
    const ALL: [Self; 7] = [
        Self::PanX,
        Self::PanY,
        Self::Zoom,
        Self::OrbitX,
        Self::OrbitY,
        Self::OrbitZ,
        Self::Disabled,
    ];
    const LABELS: [(&str, &str); 7] = [
        ("Pan X", "平移 X"),
        ("Pan Y", "平移 Y"),
        ("Zoom", "缩放"),
        ("Orbit X", "环绕 X"),
        ("Orbit Y", "环绕 Y"),
        ("Orbit Z", "环绕 Z"),
        ("Disabled", "禁用"),
    ];
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
struct Profile {
    format: String,
    version: u32,
    mapping: BTreeMap<String, Movement>,
    inversion: BTreeMap<String, bool>,
    sensitivity: BTreeMap<String, f32>,
    global_speed: f32,
    deadzone: f32,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Preset {
    Original,
    Freecad,
    Custom,
}

#[derive(Clone, Deserialize, Serialize)]
struct Preferences {
    enabled: bool,
    lock_rotation: bool,
    preset: Preset,
    profile: Profile,
    selected: String,
    named: BTreeMap<String, Profile>,
    #[serde(skip_serializing)]
    original: Profile,
    #[serde(skip_serializing)]
    freecad: Profile,
}

impl Preferences {
    fn edit(&mut self) {
        self.preset = Preset::Custom;
        self.selected.clear();
    }

    fn use_preset(&mut self, preset: Preset) {
        match preset {
            Preset::Original => self.profile = self.original.clone(),
            Preset::Freecad => self.profile = self.freecad.clone(),
            Preset::Custom => {}
        }
        self.preset = preset;
        self.selected.clear();
    }

    fn use_named(&mut self, name: String, profile: Profile) {
        self.preset = Preset::Custom;
        self.profile = profile;
        self.selected = name;
    }

    fn motion(&self, raw: Axes) -> [f32; 6] {
        let mut output = [0.0_f32; 6];
        for (axis, value) in AXES.into_iter().zip(normalized(raw)) {
            let action = self.profile.mapping[axis] as usize;
            if action >= output.len()
                || (self.lock_rotation && action >= Movement::OrbitX as usize)
                || value.abs() <= self.profile.deadzone
            {
                continue;
            }
            let linear = (value.abs() - self.profile.deadzone) / (1.0 - self.profile.deadzone);
            let shaped = (0.6 * linear * linear + 0.4 * linear).copysign(value);
            let speed = self.profile.sensitivity[axis];
            output[action] += if self.profile.inversion[axis] {
                -shaped * speed
            } else {
                shaped * speed
            };
        }
        output.map(|value| value.clamp(-1.0, 1.0))
    }

    fn apply(&self, packet: &Input, view: &mut Viewport, rect: Rect, allowed: bool) {
        if !allowed || !self.enabled || view.locked {
            return;
        }
        match *packet {
            Input::Motion(raw, dt) => {
                view.navigate_ndof(rect, self.motion(raw), dt * self.profile.global_speed);
            }
            Input::Buttons { pressed, released } => {
                debug_assert_eq!(pressed & released, 0);
                if pressed & 3 != 0 {
                    view.fit();
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Categories,
    Navigation,
    Mapping,
    Live,
}

struct Naming {
    name: String,
    profile: Profile,
    focus: bool,
}

impl Naming {
    fn valid(&self) -> bool {
        let name = self.name.trim();
        (1..=80).contains(&name.chars().count())
            && !RESERVED.contains(&name)
            && !name.chars().any(|char| char < ' ')
    }
}

struct Dialog {
    page: Page,
    draft: Option<Preferences>,
    naming: Option<Naming>,
    error: Option<String>,
}

enum Event {
    Loaded(Result<Preferences, String>),
    Saved(Result<Preferences, String>),
    Picked(Result<Option<api::PickedFile>, String>),
    Imported(String, Result<Profile, String>),
}

pub(super) struct Navigation {
    raw: RawInput,
    active: Option<Preferences>,
    dialog: Option<Dialog>,
    requesting: bool,
    events: (mpsc::Sender<Event>, mpsc::Receiver<Event>),
}

impl Navigation {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            raw: RawInput::install(cc),
            active: None,
            dialog: None,
            requesting: false,
            events: mpsc::channel(),
        }
    }

    fn request<T: DeserializeOwned>(
        &mut self,
        ctx: &Context,
        request: Request,
        finish: impl FnOnce(Result<T, String>) -> Event + Send + 'static,
    ) {
        self.requesting = true;
        let (tx, ctx) = (self.events.0.clone(), ctx.clone());
        api::fetch(request, move |result| {
            let parsed =
                result.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            let _ = tx.send(finish(parsed));
            ctx.request_repaint();
        });
    }
}

#[derive(Clone, Copy, Default)]
enum Intent {
    #[default]
    None,
    Back,
    Page(Page),
    Category(Action),
    Load,
    Save,
    Close,
    AddName,
}

impl Workbench {
    pub(super) fn load_ndof(&mut self, ctx: &Context) {
        if !self.ndof.requesting {
            let url = format!("{}/api/ndof-preferences", self.endpoint);
            self.ndof.request(ctx, Request::get(url), Event::Loaded);
        }
    }

    pub(super) fn open_ndof(&mut self, ctx: &Context) {
        self.ndof.dialog = Some(Dialog {
            page: Page::Navigation,
            draft: self.ndof.active.clone(),
            naming: None,
            error: None,
        });
        self.load_ndof(ctx);
    }

    pub(super) fn ndof_modal(&self) -> bool {
        self.ndof.dialog.is_some()
    }

    pub(super) fn poll_ndof(&mut self, ctx: &Context) {
        while let Ok(event) = self.ndof.events.1.try_recv() {
            self.ndof.requesting = false;
            match event {
                Event::Loaded(Ok(settings)) => {
                    if let Some(dialog) = self.ndof.dialog.as_mut() {
                        dialog.draft = Some(settings.clone());
                    }
                    self.ndof.active = Some(settings);
                }
                Event::Saved(Ok(settings)) => {
                    self.ndof.active = Some(settings);
                    self.ndof.dialog = None;
                }
                Event::Picked(Ok(Some(file))) if self.ndof.dialog.is_some() => {
                    let mut name = file
                        .name
                        .strip_suffix(".json")
                        .unwrap_or_else(|| {
                            file.name
                                .rsplit_once('.')
                                .map_or(&file.name, |(name, _)| name)
                        })
                        .trim()
                        .to_owned();
                    if RESERVED.contains(&name.as_str()) {
                        name.push_str(" (imported)");
                    }
                    let url = format!("{}/api/ndof-profile", self.endpoint);
                    self.ndof.request(
                        ctx,
                        Request::with_bytes(url, "application/json", file.bytes),
                        move |result| Event::Imported(name, result),
                    );
                }
                Event::Picked(Ok(_)) => {}
                Event::Imported(name, Ok(profile)) => {
                    if let Some(dialog) = self.ndof.dialog.as_mut()
                        && let Some(draft) = dialog.draft.as_mut()
                    {
                        let candidate = Naming {
                            name,
                            profile,
                            focus: true,
                        };
                        if !candidate.valid() || draft.named.contains_key(&candidate.name) {
                            dialog.naming = Some(candidate);
                        } else {
                            draft
                                .named
                                .insert(candidate.name.clone(), candidate.profile.clone());
                            draft.use_named(candidate.name, candidate.profile);
                        }
                    }
                }
                Event::Loaded(Err(error))
                | Event::Saved(Err(error))
                | Event::Picked(Err(error))
                | Event::Imported(_, Err(error)) => {
                    if let Some(dialog) = self.ndof.dialog.as_mut() {
                        dialog.error = Some(error);
                    }
                }
            }
        }
    }

    pub(super) fn navigate_ndof(&mut self, allowed: bool, rect: Option<Rect>) {
        if let (Some(rect), Some(prefs)) = (rect, &self.ndof.active) {
            self.ndof
                .raw
                .drain(|packet| prefs.apply(packet, &mut self.viewport, rect, allowed));
        }
    }

    pub(super) fn discard_ndof_motion(&self) {
        self.ndof.raw.drain(|_| {});
    }

    fn ndof_preset<'a>(&self, draft: &'a Preferences) -> &'a str {
        match draft.preset {
            Preset::Original => self.t("Original", "原始设置"),
            Preset::Freecad => self.t("FreeCAD-style", "FreeCAD 风格"),
            Preset::Custom if !draft.selected.is_empty() => &draft.selected,
            Preset::Custom => self.t("Custom", "自定义"),
        }
    }

    fn ndof_status(&self, status: Status) -> (&str, &str) {
        match status {
            Status::Unavailable => (
                self.t("Raw Input unavailable", "Raw Input 不可用"),
                self.t(
                    "Windows could not register 3D mouse input.",
                    "Windows 无法注册 3D 鼠标输入。",
                ),
            ),
            Status::Waiting => (
                self.t("Waiting for device input", "等待设备输入"),
                self.t(
                    "Move the SpaceMouse cap to see live readings.",
                    "轻推 SpaceMouse 控制帽，即可查看实时读数。",
                ),
            ),
            Status::Detected => (
                self.t("Device detected", "已检测到设备"),
                self.t(
                    "Move the cap to show its first reading.",
                    "轻推控制帽，即可查看首份读数。",
                ),
            ),
            Status::Receiving => (
                self.t("Receiving device input", "正在接收设备输入"),
                self.t(
                    "Live readings show the six physical axes.",
                    "实时读数显示六个物理轴。",
                ),
            ),
        }
    }

    pub(super) fn ndof_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.ndof.dialog.take() else {
            return;
        };
        let width = (ctx.content_rect().width() - 24.0).min(940.0) - 48.0;
        let height = (ctx.content_rect().height() - 24.0).min(650.0) - 48.0;
        let wide = width - 176.0 >= 690.0;
        let busy = self.ndof.requesting;
        let mut intent = Intent::None;
        let modal = chrome::modal_inset(ctx, "ndof_preferences", 24, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                if !wide && dialog.page != Page::Categories {
                    if ui.button(self.t("Preferences", "偏好设置")).clicked() {
                        intent = Intent::Page(Page::Categories);
                    }
                    ui.label(
                        RichText::new(self.t("/   3D Mouse", "/   3D 鼠标")).color(chrome::colors(ui).muted),
                    );
                } else {
                    ui.heading(self.t("Preferences", "偏好设置"));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("×")
                        .on_hover_text(self.t("Close", "关闭"))
                        .clicked()
                    {
                        intent = Intent::Close;
                    }
                });
            });
            ui.separator();
            ui.add_enabled_ui(!busy, |ui| {
                let body_height = (height - 140.0).max(160.0);
                ui.horizontal_top(|ui| {
                    if wide {
                        ui.allocate_ui_with_layout(
                            Vec2::new(138.0, body_height),
                            Layout::top_down(Align::Min),
                            |ui| {
                                self.ndof_categories(ui, true, &mut intent);
                            },
                        );
                        let (line, _) = ui
                            .allocate_exact_size(Vec2::new(1.0, body_height), egui::Sense::hover());
                        ui.painter()
                            .vline(line.center().x, line.y_range(), (1.0, chrome::colors(ui).line));
                    }
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), body_height),
                        Layout::top_down(Align::Min),
                        |ui| {
                            if dialog.page == Page::Categories {
                                self.ndof_categories(ui, false, &mut intent);
                                return;
                            }
                            let body_top = ui.cursor().top();
                            let page = dialog.page;
                            ui.horizontal(|ui| {
                                if matches!(page, Page::Mapping | Page::Live)
                                    && ui
                                        .button("←")
                                        .on_hover_text(self.t("Back", "返回"))
                                        .clicked()
                                {
                                    intent = Intent::Back;
                                }
                                ui.heading(match page {
                                    Page::Mapping => self.t("Axis mapping", "六轴映射"),
                                    Page::Live => self.t("Live input", "实时读数"),
                                    _ => self.t("3D Mouse", "3D 鼠标"),
                                });
                                ui.with_layout(
                                    Layout::right_to_left(Align::Center),
                                    |ui| match page {
                                        Page::Mapping if dialog.draft.is_some() => {
                                            ui.add_enabled_ui(dialog.naming.is_none(), |ui| {
                                                self.ndof_preset_picker(
                                                    ui,
                                                    dialog.draft.as_mut().unwrap(),
                                                )
                                            });
                                        }
                                        Page::Live => {
                                            ui.label(
                                                RichText::new("Windows Raw Input")
                                                    .color(chrome::colors(ui).muted)
                                                    .size(14.0),
                                            );
                                        }
                                        _ => {}
                                    },
                                );
                            });
                            if let Some(error) = &dialog.error {
                                ui.label(
                                    RichText::new(self.t(
                                        "Could not complete the settings request.",
                                        "无法完成设置操作。",
                                    ))
                                    .color(chrome::colors(ui).marker),
                                );
                                ui.label(RichText::new(error).size(14.0));
                            }
                            let (status, raw) = self.ndof.raw.reading();
                            let room = (body_height - (ui.cursor().top() - body_top)).max(72.0);
                            egui::ScrollArea::vertical()
                                .id_salt(("ndof_body", page as u8))
                                .max_height(room)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    if let Some(draft) = dialog.draft.as_mut() {
                                        match page {
                                            Page::Navigation => {
                                                self.ndof_navigation(ui, status, draft, &mut intent)
                                            }
                                            Page::Mapping => self.ndof_mapping(
                                                ui,
                                                draft,
                                                &mut dialog.naming,
                                                &mut intent,
                                            ),
                                            Page::Live => self.ndof_live(ui, status, raw),
                                            Page::Categories => {}
                                        }
                                    } else if busy {
                                        ui.spinner();
                                    } else if ui.button(self.t("Retry", "重试")).clicked() {
                                        intent = Intent::Load;
                                    }
                                });
                        },
                    );
                });
            });
            chrome::dialog_footer(ui, |ui| {
                if let Some(naming) = &dialog.naming {
                    let exists = dialog
                        .draft
                        .as_ref()
                        .is_some_and(|draft| draft.named.contains_key(naming.name.trim()));
                    let label = if exists {
                        self.t("Replace profile", "替换配置")
                    } else {
                        self.t("Add profile", "加入配置")
                    };
                    if ui
                        .add_enabled(!busy && naming.valid(), chrome::dialog_primary(label))
                        .clicked()
                    {
                        intent = Intent::AddName;
                    }
                    if ui
                        .add(chrome::dialog_secondary(self.t("Back", "返回")))
                        .clicked()
                    {
                        intent = Intent::Back;
                    }
                } else {
                    if ui
                        .add_enabled(
                            !busy && dialog.draft.is_some(),
                            chrome::dialog_primary(self.t("Save", "保存")),
                        )
                        .clicked()
                    {
                        intent = Intent::Save;
                    }
                    if ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked()
                    {
                        intent = Intent::Close;
                    }
                }
            });
        });
        if busy {
            self.ndof.dialog = Some(dialog);
            return;
        }
        if modal.should_close() && matches!(intent, Intent::None) {
            intent = if dialog.naming.is_some() || matches!(dialog.page, Page::Mapping | Page::Live)
            {
                Intent::Back
            } else {
                Intent::Close
            };
        }
        match intent {
            Intent::None => {}
            Intent::Close => return,
            Intent::Back if dialog.naming.is_some() => dialog.naming = None,
            Intent::Back => {
                dialog.page = Page::Navigation;
                dialog.error = None;
            }
            Intent::Page(page) => {
                dialog.page = page;
                dialog.naming = None;
                dialog.error = None;
            }
            Intent::Category(action) => {
                self.run(ctx, action);
                if action == Action::Preferences {
                    self.imports.show_import_category();
                }
                return;
            }
            Intent::AddName => {
                if let Some(naming) = dialog.naming.take()
                    && let Some(draft) = &mut dialog.draft
                {
                    let name = naming.name.trim().to_owned();
                    draft.named.insert(name.clone(), naming.profile.clone());
                    draft.use_named(name, naming.profile);
                }
            }
            Intent::Load if dialog.draft.is_none() => {
                dialog.error = None;
                self.load_ndof(ctx);
            }
            Intent::Load => {
                dialog.error = None;
                self.ndof.requesting = true;
                let (tx, ctx) = (self.ndof.events.0.clone(), ctx.clone());
                api::pick_assets(
                    self.t("SpaceMouse profile", "3D 鼠标配置"),
                    &["json"],
                    false,
                    Some(PROFILE_LIMIT),
                    move |result| {
                        let _ =
                            tx.send(Event::Picked(result.map(|files| files.into_iter().next())));
                        ctx.request_repaint();
                    },
                );
            }
            Intent::Save => {
                if let Some(draft) = &dialog.draft {
                    let url = format!("{}/api/ndof-preferences", self.endpoint);
                    let data =
                        serde_json::to_value(draft).expect("validated SpaceMouse preferences");
                    dialog.error = None;
                    self.ndof
                        .request(ctx, api::json_request(url, data), Event::Saved);
                }
            }
        }
        self.ndof.dialog = Some(dialog);
    }

    fn ndof_categories(&self, ui: &mut Ui, selected: bool, intent: &mut Intent) {
        for (label, action) in [
            (self.t("Import", "导入"), Action::Preferences),
            (self.t("Units", "单位"), Action::DocumentUnits),
            (self.t("Shortcuts", "快捷键"), Action::Shortcuts),
        ] {
            if chrome::menu_row(ui, label, "", false, self.enabled(action, ui.ctx())).clicked() {
                *intent = Intent::Category(action);
            }
        }
        if chrome::menu_row(ui, self.t("3D Mouse", "3D 鼠标"), "", selected, true).clicked() {
            *intent = Intent::Page(Page::Navigation);
        }
    }

    fn ndof_navigation(
        &self,
        ui: &mut Ui,
        status: Status,
        draft: &mut Preferences,
        intent: &mut Intent,
    ) {
        ui.add_space(12.0);
        let (title, caption) = self.ndof_status(status);
        ui.horizontal(|ui| {
            device_icon(ui);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).size(19.0).strong());
                ui.label(RichText::new(caption).size(15.0).color(chrome::colors(ui).muted));
            });
        });
        ui.add_space(10.0);
        ui.separator();
        self.ndof_toggle(
            ui,
            self.t("Enable 3D mouse navigation", "启用 3D 鼠标导航"),
            None,
            &mut draft.enabled,
        );
        ui.horizontal(|ui| {
            let label = ui.label(self.t("Navigation speed", "导航速度"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if speed(ui, &mut draft.profile.global_speed, &label) {
                    draft.edit();
                }
            });
        });
        self.ndof_toggle(
            ui,
            self.t("Lock rotation", "锁定旋转"),
            Some(self.t(
                "Pan and zoom for plan drawing.",
                "仅平移和缩放，便于绘制平面图。",
            )),
            &mut draft.lock_rotation,
        );
        ui.separator();
        let suffix = format!("{}   ›", self.ndof_preset(draft));
        if chrome::menu_row(ui, self.t("Axis mapping", "六轴映射"), &suffix, false, true).clicked()
        {
            *intent = Intent::Page(Page::Mapping);
        }
        if chrome::menu_row(ui, self.t("Live input", "实时读数"), "›", false, true).clicked()
        {
            *intent = Intent::Page(Page::Live);
        }
    }

    fn ndof_toggle(&self, ui: &mut Ui, title: &str, hint: Option<&str>, value: &mut bool) {
        ui.horizontal(|ui| {
            let label = ui
                .vertical(|ui| {
                    let label = ui.label(title);
                    if let Some(hint) = hint {
                        ui.label(RichText::new(hint).size(14.0).color(chrome::colors(ui).muted));
                    }
                    label
                })
                .inner;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.checkbox(value, "").labelled_by(label.id);
            });
        });
    }

    fn ndof_preset_picker(&self, ui: &mut Ui, draft: &mut Preferences) {
        chrome::combo_box("ndof_presets")
            .width(150.0)
            .selected_text(self.ndof_preset(draft).to_owned())
            .show_ui(ui, |ui| {
                for (preset, en, zh) in [
                    (Preset::Original, "Original", "原始设置"),
                    (Preset::Freecad, "FreeCAD-style", "FreeCAD 风格"),
                    (Preset::Custom, "Custom", "自定义"),
                ] {
                    if chrome::menu_row(
                        ui,
                        self.t(en, zh),
                        "",
                        preset == draft.preset && draft.selected.is_empty(),
                        true,
                    )
                    .clicked()
                    {
                        draft.use_preset(preset);
                    }
                }
                for (name, profile) in &draft.named {
                    if chrome::menu_row(ui, name, "", *name == draft.selected, true).clicked() {
                        let (name, profile) = (name.clone(), profile.clone());
                        draft.use_named(name, profile);
                        break;
                    }
                }
            });
        ui.label(
            RichText::new(self.t("Preset", "预设"))
                .color(chrome::colors(ui).muted)
                .size(14.0),
        );
    }

    fn ndof_mapping(
        &self,
        ui: &mut Ui,
        draft: &mut Preferences,
        naming: &mut Option<Naming>,
        intent: &mut Intent,
    ) {
        let wide = ui.available_width() >= 690.0;
        let size = ui.available_width();
        let axis_width = size - 456.0;
        ui.add_enabled_ui(naming.is_none(), |ui| {
            if wide {
                ui.horizontal(|ui| {
                    for (width, label) in [
                        (axis_width, self.t("Physical axis", "物理轴")),
                        (210.0, self.t("Camera action", "相机动作")),
                        (66.0, self.t("Invert", "反向")),
                        (120.0, self.t("Speed", "速度")),
                    ] {
                        ui.add_sized(
                            [width, 22.0],
                            egui::Label::new(RichText::new(label).color(chrome::colors(ui).muted).size(14.0)),
                        );
                    }
                });
                ui.separator();
            }
            for (index, (axis, (en, zh))) in AXES
                .into_iter()
                .zip([
                    ("Move left / right", "左 / 右移动"),
                    ("Move up / down", "上 / 下移动"),
                    ("Push / pull", "前推 / 后拉"),
                    ("Tilt forward / back", "前 / 后倾斜"),
                    ("Twist left / right", "左 / 右扭转"),
                    ("Roll left / right", "左 / 右滚转"),
                ])
                .enumerate()
            {
                let mut action = draft.profile.mapping[axis];
                let mut inverted = draft.profile.inversion[axis];
                let mut gain = draft.profile.sensitivity[axis];
                let label = self.t(en, zh);
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        if wide {
                            ui.add_sized([axis_width, 38.0], egui::Label::new(label));
                            self.ndof_movement(ui, &mut action);
                            ui.allocate_ui_with_layout(
                                Vec2::new(66.0, 36.0),
                                Layout::centered_and_justified(egui::Direction::LeftToRight),
                                |ui| {
                                    ui.checkbox(&mut inverted, "")
                                        .on_hover_text(self.t("Invert", "反向"));
                                },
                            );
                            let label = ui.label("");
                            speed(ui, &mut gain, &label);
                        } else {
                            ui.label(label);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                self.ndof_movement(ui, &mut action)
                            });
                        }
                    });
                    if !wide {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut inverted, self.t("Invert", "反向"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let response = ui.label("");
                                speed(ui, &mut gain, &response);
                                ui.label(
                                    RichText::new(self.t("Speed", "速度"))
                                        .size(14.0)
                                        .color(chrome::colors(ui).muted),
                                );
                            });
                        });
                    }
                });
                if (action, inverted, gain)
                    != (
                        draft.profile.mapping[axis],
                        draft.profile.inversion[axis],
                        draft.profile.sensitivity[axis],
                    )
                {
                    *draft.profile.mapping.get_mut(axis).unwrap() = action;
                    *draft.profile.inversion.get_mut(axis).unwrap() = inverted;
                    *draft.profile.sensitivity.get_mut(axis).unwrap() = gain;
                    draft.edit();
                }
                ui.separator();
            }
        });
        if let Some(naming) = naming {
            let label = ui.label(self.t("Profile name", "配置名称"));
            let input = ui
                .add(chrome::dialog_input(egui::TextEdit::singleline(
                    &mut naming.name,
                )))
                .labelled_by(label.id);
            let focus = std::mem::take(&mut naming.focus);
            if focus {
                input.request_focus();
            }
            if naming.valid()
                && input.lost_focus()
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
            {
                *intent = Intent::AddName;
            }
            let name = naming.name.trim();
            if !naming.valid() && !name.is_empty() {
                ui.label(
                    RichText::new(self.t(
                        "Choose a different name (1–80 characters).",
                        "请选择其他名称（1–80 个字符）。",
                    ))
                    .color(chrome::colors(ui).marker),
                );
            } else if draft.named.contains_key(name) {
                ui.label(
                    RichText::new(self.t(
                        "This name is in use. Replacing it updates its axis mapping and speeds.",
                        "已有同名配置。替换会更新它的轴映射和速度。",
                    ))
                    .color(chrome::colors(ui).muted)
                    .size(14.0),
                );
            }
            if focus || input.changed() {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui.button(self.t("Load profile…", "加载配置…")).clicked() {
                    *intent = Intent::Load;
                }
                if ui
                    .button(self.t("Save as profile…", "另存为配置…"))
                    .clicked()
                {
                    *naming = Some(Naming {
                        name: draft.selected.clone(),
                        profile: draft.profile.clone(),
                        focus: true,
                    });
                    ui.scroll_to_cursor(Some(Align::BOTTOM));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Reset to defaults", "恢复默认")).clicked() {
                        draft.use_preset(Preset::Original);
                        draft.enabled = true;
                        draft.lock_rotation = false;
                    }
                });
            });
        }
    }

    fn ndof_movement(&self, ui: &mut Ui, action: &mut Movement) {
        let (en, zh) = Movement::LABELS[*action as usize];
        chrome::combo_box("ndof_action")
            .width(210.0)
            .selected_text(self.t(en, zh))
            .show_ui(ui, |ui| {
                for (item, (en, zh)) in Movement::ALL.into_iter().zip(Movement::LABELS) {
                    chrome::combo_option(ui, action, item, self.t(en, zh));
                }
            });
    }

    fn ndof_live(&self, ui: &mut Ui, status: Status, raw: Option<Axes>) {
        let instruction = match status {
            Status::Receiving => self.t(
                "Move the cap one axis at a time.",
                "每次沿一个轴轻推控制帽。",
            ),
            _ => self.ndof_status(status).0,
        };
        ui.label(RichText::new(instruction).color(chrome::colors(ui).muted).size(15.0));
        let reading = raw.map(normalized);
        let widths = [0.22, 0.15, 0.27, 0.36].map(|part| (ui.available_width() - 40.0) * part);
        let headings = [
            self.t("Device axis", "设备轴"),
            self.t("Raw", "原始值"),
            self.t("Movement", "物理动作"),
            self.t("Normalized", "归一化"),
        ];
        ui.horizontal(|ui| {
            for (width, head) in widths.into_iter().zip(headings) {
                ui.add_sized(
                    [width, 24.0],
                    egui::Label::new(RichText::new(head).color(chrome::colors(ui).muted).size(14.0)),
                );
            }
        });
        ui.separator();
        for (raw_index, (axis, en, zh, index)) in [
            ("X", "Right", "右移", 0),
            ("Y", "Forward", "前推", 2),
            ("Z", "Up", "上移", 1),
            ("RX", "Tilt", "倾斜", 3),
            ("RY", "Roll", "滚转", 5),
            ("RZ", "Twist", "扭转", 4),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                let value = reading.map(|values| values[index]);
                ui.add_sized([widths[0], 29.0], egui::Label::new(axis));
                let raw = raw.map_or_else(
                    || "—".to_owned(),
                    |axes| {
                        let value = axes[raw_index];
                        if value > 0 {
                            format!("{value:+}")
                        } else {
                            value.to_string()
                        }
                    },
                );
                ui.add_sized([widths[1], 29.0], egui::Label::new(raw));
                ui.add_sized([widths[2], 29.0], egui::Label::new(self.t(en, zh)));
                let (line, _) = ui.allocate_exact_size(
                    Vec2::new((widths[3] - 68.0).max(14.0), 24.0),
                    egui::Sense::hover(),
                );
                let center = line.center();
                let painter = ui.painter();
                painter.hline(line.x_range(), center.y, (1.0, chrome::colors(ui).line));
                painter.vline(
                    center.x,
                    center.y - 4.0..=center.y + 4.0,
                    (1.0, chrome::colors(ui).muted),
                );
                if let Some(value) = value {
                    painter.line_segment(
                        [center, center + Vec2::X * (line.width() * value * 0.5)],
                        (2.5, chrome::colors(ui).ink),
                    );
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(value.map_or_else(
                        || "—".to_owned(),
                        |value| {
                            if value == 0.0 {
                                "0.00".to_owned()
                            } else {
                                format!("{value:+.2}")
                            }
                        },
                    ));
                });
            });
            ui.separator();
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.t("Normalized range", "归一化范围"))
                    .color(chrome::colors(ui).muted)
                    .size(14.0),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("−1.00…+1.00").color(chrome::colors(ui).muted).size(14.0));
            });
        });
    }
}

fn speed(ui: &mut Ui, value: &mut f32, label: &egui::Response) -> bool {
    let mut percentage = (*value * 100.0).round() as i32;
    let mut changed = false;
    // The speed control keeps its internal order even when right-aligned.
    ui.allocate_ui_with_layout(
        Vec2::new(132.0, 34.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let smaller = ui
                .add_enabled(
                    percentage > 25,
                    egui::Button::new("−").min_size(Vec2::new(26.0, 32.0)),
                )
                .clicked();
            let field = egui::DragValue::new(&mut percentage)
                .range(25..=400)
                .speed(1)
                .suffix(" %");
            changed = ui
                .add_sized([78.0, 32.0], field)
                .labelled_by(label.id)
                .changed();
            let larger = ui
                .add_enabled(
                    percentage < 400,
                    egui::Button::new("+").min_size(Vec2::new(26.0, 32.0)),
                )
                .clicked();
            if smaller || larger {
                percentage = (percentage + if larger { 25 } else { -25 }).clamp(25, 400);
                changed = true;
            }
        },
    );
    if changed {
        *value = percentage as f32 / 100.0;
    }
    changed
}

fn device_icon(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(62.0, 58.0), egui::Sense::hover());
    let painter = ui.painter();
    let stroke = egui::Stroke::new(2.0_f32, chrome::colors(ui).ink);
    let center = rect.center();
    for (dy, w, h) in [(14.0, 28.0, 9.0), (8.0, 22.0, 11.0), (-9.0, 18.0, 8.0)] {
        painter.add(egui::epaint::EllipseShape::stroke(
            center + Vec2::Y * dy,
            Vec2::new(w, h),
            stroke,
        ));
    }
    for dx in [-18.0, 18.0] {
        painter.line_segment(
            [center + Vec2::new(dx, -9.0), center + Vec2::new(dx, 8.0)],
            stroke,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ndof_input::sample_reports;

    fn preferences() -> Preferences {
        let profile = Profile {
            format: "formo.ndof.profile".into(),
            version: 1,
            mapping: AXES
                .into_iter()
                .zip(Movement::ALL)
                .map(|(axis, mapping)| (axis.to_owned(), mapping))
                .collect(),
            inversion: AXES
                .into_iter()
                .map(|axis| (axis.to_owned(), false))
                .collect(),
            sensitivity: AXES
                .into_iter()
                .map(|axis| (axis.to_owned(), 1.0))
                .collect(),
            global_speed: 1.0,
            deadzone: 0.05,
        };
        Preferences {
            enabled: true,
            lock_rotation: false,
            preset: Preset::Custom,
            profile: profile.clone(),
            selected: String::new(),
            named: BTreeMap::new(),
            original: profile.clone(),
            freecad: profile,
        }
    }

    #[test]
    fn hid_to_active_camera_includes_roll_speed_gating_and_fit_buttons() {
        let mut preferences = preferences();
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(600.0, 400.0));
        // Compare the HID movement at the same aspect as the displayed overview.
        let mut active = Viewport::empty_in(0, canvas);
        let inactive = Viewport::empty(1);
        let untouched = inactive.camera_pose();
        let initial = active.camera_pose();
        // X +350, Y +350, Z -350, RX -350, RY +350, RZ -350.
        let bytes = [1, 94, 1, 94, 1, 162, 254, 162, 254, 94, 1, 162, 254];
        let samples = sample_reports(&bytes, 13);
        assert_eq!(
            preferences.motion([350, 350, -350, -350, 350, -350]),
            [1.0; 6]
        );
        for sample in &samples {
            preferences.apply(sample, &mut active, canvas, false);
        }
        assert!(active.camera_pose().same_framing(&initial));
        active.locked = true;
        for sample in &samples {
            preferences.apply(sample, &mut active, canvas, true);
        }
        assert!(active.camera_pose().same_framing(&initial));
        active.locked = false;
        preferences.enabled = false;
        for sample in &samples {
            preferences.apply(sample, &mut active, canvas, true);
        }
        assert!(active.camera_pose().same_framing(&initial));
        preferences.enabled = true;
        preferences.lock_rotation = true;
        for sample in &samples {
            preferences.apply(sample, &mut active, canvas, true);
        }
        let translated = active.camera_pose();
        assert_ne!(initial.target, translated.target);
        assert!(translated.distance > initial.distance);
        let orientation = |pose| {
            let data = serde_json::to_value(pose).unwrap();
            [
                data["yaw"].as_f64().unwrap(),
                data["pitch"].as_f64().unwrap(),
            ]
        };
        assert_eq!(orientation(initial), orientation(translated));
        assert_eq!(initial.roll_deg, translated.roll_deg);
        preferences.lock_rotation = false;
        preferences.profile.global_speed = 2.0;
        *preferences.profile.inversion.get_mut("roll").unwrap() = true;
        *preferences.profile.sensitivity.get_mut("roll").unwrap() = 0.5;
        for sample in &samples {
            preferences.apply(sample, &mut active, canvas, true);
        }
        let rotated = active.camera_pose();
        let [yaw, pitch] = orientation(rotated);
        let [previous_yaw, previous_pitch] = orientation(translated);
        assert!(yaw < previous_yaw && pitch > previous_pitch);
        assert!((rotated.roll_deg - (-2.0_f32 / 60.0).to_degrees()).abs() < 0.0001);
        let expected_fit = Viewport::empty(0).camera_pose().target;
        for button in [1, 2] {
            for sample in &samples {
                preferences.apply(sample, &mut active, canvas, true);
            }
            let buttons = sample_reports(&[3, button, 3, 0], 2);
            preferences.apply(&buttons[1], &mut active, canvas, true);
            assert_ne!(active.camera_pose().target, expected_fit);
            preferences.apply(&buttons[0], &mut active, canvas, true);
            assert_eq!(active.camera_pose().target, expected_fit);
        }
        assert!(inactive.camera_pose().same_framing(&untouched));
    }
}
