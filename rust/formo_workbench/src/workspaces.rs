use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Context, RichText, Ui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{DocumentAction, Panel, Workbench};
use crate::{
    api,
    chrome,
};

const ENDPOINT: &str = "/api/workspace-preferences";

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum WorkspaceProfile {
    #[default]
    Foldline,
    Original,
    Cad,
    Bim,
    Simple,
}

impl WorkspaceProfile {
    const ALL: [Self; 5] = [
        Self::Foldline,
        Self::Cad,
        Self::Bim,
        Self::Simple,
        Self::Original,
    ];

    fn label(self, app: &Workbench) -> &'static str {
        match self {
            Self::Foldline => "FORMO · 方墨",
            Self::Original => app.t("Classic workspace", "经典工作区"),
            Self::Cad => app.t("CAD / Technical Drawing", "CAD／技术制图"),
            Self::Bim => app.t("BIM / Building Modeling", "BIM／建筑建模"),
            Self::Simple => app.t("Easy 3D Modeling", "基础建模"),
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum UnitProfile {
    Metric,
    Centimetric,
    Millimetric,
    Imperial,
    Custom,
}

impl UnitProfile {
    const ALL: [Self; 5] = [
        Self::Metric,
        Self::Centimetric,
        Self::Millimetric,
        Self::Imperial,
        Self::Custom,
    ];

    fn label(self, app: &Workbench) -> &'static str {
        match self {
            Self::Metric => app.t("Metres", "米"),
            Self::Centimetric => app.t("Centimetres", "厘米"),
            Self::Millimetric => app.t("Millimetres", "毫米"),
            Self::Imperial => app.t("Imperial (feet and inches)", "英制（英尺和英寸）"),
            Self::Custom => app.t("Saved custom units", "已保存的自定义单位"),
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Metric => "m · m² · m³ · °",
            Self::Centimetric => "cm · cm² · cm³ · °",
            Self::Millimetric => "mm · mm² · cm³ · °",
            Self::Imperial => "ft-in, 1/16″ · ft² · ft³ · °",
            Self::Custom => "",
        }
    }
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
struct InspectorLayout {
    panel: String,
    visible: Option<bool>,
}

impl InspectorLayout {
    fn from_panel(panel: Panel, visible: Option<bool>) -> Self {
        let code = match panel {
            Panel::Structure => "structure",
            Panel::Layers => "layers",
            Panel::Scenes => "scenes",
            Panel::Display => "display",
            Panel::Styles => "styles",
            Panel::Components => "components",
            Panel::Parts => "parts",
            Panel::Annotations => "annotations",
            Panel::Drawing => "drawing",
            Panel::Bim => "bim",
            Panel::Terrain => "terrain",
            Panel::SolidInspector => "solid_inspector",
            Panel::AiAssistant => "ai_assistant",
            #[cfg(not(target_arch = "wasm32"))]
            Panel::Blender => "blender",
            #[cfg(windows)]
            Panel::PhotoMatch => "photo_match",
        };
        Self {
            panel: code.into(),
            visible,
        }
    }

    fn panel(&self) -> Panel {
        match self.panel.as_str() {
            "layers" => Panel::Layers,
            "scenes" => Panel::Scenes,
            "display" => Panel::Display,
            "styles" => Panel::Styles,
            "components" => Panel::Components,
            "parts" => Panel::Parts,
            "annotations" => Panel::Annotations,
            "drawing" => Panel::Drawing,
            "bim" => Panel::Bim,
            "terrain" => Panel::Terrain,
            "solid_inspector" => Panel::SolidInspector,
            "ai_assistant" => Panel::AiAssistant,
            #[cfg(not(target_arch = "wasm32"))]
            "blender" => Panel::Blender,
            #[cfg(windows)]
            "photo_match" => Panel::PhotoMatch,
            _ => Panel::Structure,
        }
    }
}

#[derive(Clone, Deserialize)]
struct Preferences {
    profile: WorkspaceProfile,
    layout: InspectorLayout,
    ask_units: bool,
    unit_profile: UnitProfile,
}

#[derive(Clone, Copy)]
struct Draft {
    profile: WorkspaceProfile,
    ask: bool,
    units: UnitProfile,
    reset: bool,
}

impl Draft {
    fn from_preferences(preferences: &Preferences) -> Self {
        Self {
            profile: preferences.profile,
            ask: preferences.ask_units,
            units: preferences.unit_profile,
            reset: false,
        }
    }
}

enum Reply {
    Loaded(Result<Preferences, String>),
    Saved(Result<Preferences, String>),
}

pub(super) struct Workspaces {
    preferences: Option<Preferences>,
    open: bool,
    draft: Option<Draft>,
    first_units: Option<Draft>,
    asked: bool,
    loading: bool,
    saving: bool,
    new_pending: bool,
    error: Option<String>,
    replies: (Sender<Reply>, Receiver<Reply>),
}

impl Default for Workspaces {
    fn default() -> Self {
        Self {
            preferences: None,
            open: false,
            draft: None,
            first_units: None,
            asked: false,
            loading: false,
            saving: false,
            new_pending: false,
            error: None,
            replies: mpsc::channel(),
        }
    }
}

impl Workbench {
    pub(super) fn load_workspaces(&mut self, ctx: &Context) {
        if !self.workspaces.loading {
            self.workspaces.loading = true;
            self.workspace_request(ctx, None);
        }
    }

    fn workspace_request(&self, ctx: &Context, options: Option<Value>) {
        let url = format!("{}{}", self.endpoint, ENDPOINT);
        let saved = options.is_some();
        let request = match options {
            Some(values) => api::json_request(url, values),
            None => api::Request::get(url),
        };
        let tx = self.workspaces.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            let result = result.and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())
            });
            let _ = tx.send(if saved {
                Reply::Saved(result)
            } else {
                Reply::Loaded(result)
            });
            ctx.request_repaint();
        });
    }

    pub(super) fn open_workspaces(&mut self, ctx: &Context) {
        self.workspaces.open = true;
        self.workspaces.error = None;
        self.workspaces.draft = self
            .workspaces
            .preferences
            .as_ref()
            .map(Draft::from_preferences);
        if self.workspaces.draft.is_none() {
            self.load_workspaces(ctx);
        }
    }

    pub(super) fn workspaces_modal(&self) -> bool {
        self.workspaces.open || self.workspaces.first_units.is_some()
    }

    pub(super) fn offer_start_units(&mut self, ctx: &Context) -> bool {
        if self.workspaces.asked {
            return false;
        }
        if let Some(preferences) = &self.workspaces.preferences {
            if preferences.ask_units {
                self.workspaces.asked = true;
                self.workspaces.first_units = Some(Draft::from_preferences(preferences));
                return true;
            }
        } else if self.workspaces.loading {
            self.workspaces.new_pending = true;
            ctx.request_repaint();
            return true;
        }
        false
    }

    pub(super) fn remember_workspace_panel(&mut self, ctx: &Context) {
        let Some(preferences) = self.workspaces.preferences.as_mut() else {
            return;
        };
        // Compact windows have a temporary panel toggle. Persist the full layout only.
        let visible = if self.narrow_layout { self.other_inspector_open } else { self.inspector_open };
        let layout = InspectorLayout::from_panel(self.panel, visible);
        if layout == preferences.layout {
            return;
        }
        preferences.layout = layout.clone();
        let url = format!("{}{}", self.endpoint, ENDPOINT);
        let request = api::json_request(
            url,
            json!({"operation":"remember", "profile":preferences.profile, "layout":layout}),
        );
        let ctx = ctx.clone();
        api::fetch(request, move |_| ctx.request_repaint());
    }

    pub(super) fn poll_workspaces(&mut self, ctx: &Context) {
        while let Ok(reply) = self.workspaces.replies.1.try_recv() {
            let (result, saved) = match reply {
                Reply::Loaded(result) => (result, false),
                Reply::Saved(result) => (result, true),
            };
            self.workspaces.loading = false;
            self.workspaces.saving = false;
            match result {
                Ok(preferences) => {
                    let layout_changed = self.workspaces.preferences.as_ref().is_none_or(|old| {
                        old.profile != preferences.profile || old.layout != preferences.layout
                    });
                    if saved || layout_changed {
                        let panel = preferences.layout.panel();
                        self.panel = if panel == Panel::AiAssistant && self.private_desktop_token().is_none() {
                            Panel::Structure
                        } else {
                            panel
                        };
                        if self.narrow_layout {
                            self.other_inspector_open = preferences.layout.visible;
                        } else {
                            self.inspector_open = preferences.layout.visible;
                        }
                        if self.panel == Panel::AiAssistant {
                            self.open_assistant(ctx);
                        }
                    }
                    self.workspaces.preferences = Some(preferences.clone());
                    if saved {
                        self.workspaces.open = false;
                        self.workspaces.draft = None;
                    } else if self.workspaces.open {
                        self.workspaces.draft = Some(Draft::from_preferences(&preferences));
                    }
                }
                Err(error) => self.workspaces.error = Some(error),
            }
        }
        if !self.workspaces.loading
            && !self.busy
            && std::mem::take(&mut self.workspaces.new_pending)
        {
            self.create_project(ctx, DocumentAction::New);
        }
    }

    pub(super) fn workspace_dialog(&mut self, ctx: &Context) {
        if self.workspaces.open {
            let mut draft = self.workspaces.draft.take();
            let mut save = false;
            let mut cancel = false;
            let modal = chrome::modal(ctx, "native-workspaces", |ui| {
                let width = chrome::dialog_width(ctx, 716.0);
                ui.set_width(width);
                chrome::dialog_title(ui, self.t("Workspace", "工作区"));
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 175.0).max(110.0))
                    .show(ui, |ui| {
                        if let Some(draft) = &mut draft {
                            if width >= 550.0 {
                                ui.columns(2, |columns| {
                                    self.workspace_choices(&mut columns[0], draft);
                                    self.workspace_startup(&mut columns[1], draft);
                                });
                            } else {
                                self.workspace_choices(ui, draft);
                                self.workspace_startup(ui, draft);
                            }
                        } else if self.workspaces.loading {
                            ui.spinner();
                        }
                        if let Some(error) = &self.workspaces.error {
                            ui.label(RichText::new(error).color(chrome::colors(ui).marker));
                        }
                    });
                chrome::dialog_actions(ui, |ui| {
                    save = ui
                        .add_enabled(
                            draft.is_some() && !self.workspaces.saving,
                            chrome::dialog_primary(self.t("Apply", "应用")),
                        )
                        .clicked();
                    cancel = ui
                        .add_enabled(
                            !self.workspaces.saving,
                            chrome::dialog_secondary(self.t("Cancel", "取消")),
                        )
                        .clicked();
                });
            });
            if let Some(draft) = draft.filter(|_| save) {
                self.workspaces.saving = true;
                self.workspaces.error = None;
                self.workspace_request(ctx, Some(json!({"profile":draft.profile, "ask_units":draft.ask,
                                                       "unit_profile":draft.units, "reset":draft.reset})));
                self.workspaces.draft = Some(draft);
            } else if cancel || (modal.should_close() && !self.workspaces.saving) {
                self.workspaces.open = false;
            } else {
                self.workspaces.draft = draft;
            }
        }
        if let Some(mut draft) = self.workspaces.first_units.take() {
            let mut apply = false;
            let mut cancel = false;
            let modal = chrome::modal(ctx, "new-project-units", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 480.0));
                chrome::dialog_title(
                    ui,
                    self.t("Choose Units for the New Document", "选择新文档单位"),
                );
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 165.0).max(100.0))
                    .show(ui, |ui| {
                        for profile in UnitProfile::ALL {
                            let (label, detail) = (profile.label(self), profile.detail());
                            if chrome::menu_row(ui, label, detail, draft.units == profile, true)
                                .clicked()
                            {
                                draft.units = profile;
                            }
                        }
                        ui.add_space(6.0);
                        ui.checkbox(
                            &mut draft.ask,
                            self.t(
                                "Ask when creating the first document at startup",
                                "启动后第一次新建文档时询问单位",
                            ),
                        );
                    });
                chrome::dialog_actions(ui, |ui| {
                    apply = ui
                        .add(chrome::dialog_primary(
                            self.t("Create Document", "新建文档"),
                        ))
                        .clicked();
                    cancel = ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            });
            if apply {
                if let Some(preferences) = self.workspaces.preferences.as_mut() {
                    preferences.ask_units = draft.ask;
                    preferences.unit_profile = draft.units;
                }
                self.create_project_with_units(
                    ctx,
                    DocumentAction::New,
                    Some((draft.units, draft.ask)),
                );
            } else if !cancel && !modal.should_close() {
                self.workspaces.first_units = Some(draft);
            } else {
                self.workspaces.asked = false;
            }
        }
    }

    fn workspace_choices(&self, ui: &mut Ui, draft: &mut Draft) {
        ui.label(RichText::new(self.t("Workspace", "工作区")).strong());
        let current = self
            .workspaces
            .preferences
            .as_ref()
            .map(|preferences| preferences.profile);
        for profile in WorkspaceProfile::ALL {
            let suffix = if current == Some(profile) {
                self.t("Current", "当前")
            } else {
                ""
            };
            if chrome::menu_row(
                ui,
                profile.label(self),
                suffix,
                draft.profile == profile,
                true,
            )
            .clicked()
            {
                draft.profile = profile;
                draft.reset = false;
            }
        }
    }

    fn workspace_startup(&self, ui: &mut Ui, draft: &mut Draft) {
        ui.label(RichText::new(self.t("Getting Started", "初次使用")).strong());
        ui.label(self.t("Default document units", "默认文档单位"));
        chrome::combo_box("workspace-units")
            .width(ui.available_width())
            .truncate()
            .selected_text(draft.units.label(self))
            .show_ui(ui, |ui| {
                for profile in UnitProfile::ALL {
                    if chrome::combo_option(ui, &mut draft.units, profile, profile.label(self))
                        .clicked()
                    {
                        ui.close();
                    }
                }
            });
        ui.checkbox(
            &mut draft.ask,
            self.t(
                "Ask when creating the first document at startup",
                "启动后第一次新建文档时询问单位",
            ),
        );
        ui.add_space(10.0);
        ui.separator();
        ui.label(RichText::new(self.t("Layout", "布局")).strong());
        if ui
            .button(self.t("Restore This Workspace Layout", "恢复此工作区布局"))
            .clicked()
        {
            draft.reset = true;
        }
        if draft.reset {
            ui.label(self.t(
                "The workspace's default layout will apply.",
                "将应用此工作区的默认布局。",
            ));
        }
        ui.label(RichText::new(self.t(
            "The workspace restores the inspector panel and its visibility. Sidebar labels follow your global preference.",
            "工作区恢复右栏面板和可见性。侧栏文字沿用全局偏好。",
        )).color(chrome::colors(ui).muted));
    }
}
