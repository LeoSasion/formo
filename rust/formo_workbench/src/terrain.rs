use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align2, Context, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};
use serde::Deserialize;
use serde_json::json;

use super::{DrawnProfile, Gesture, Workbench, actions::Panel};
use crate::{
    api::{self, PickedFile, Request, Update},
    chrome,
    viewport::{ViewportResponse, ViewportTool},
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct TerrainSnapshot {
    surfaces: Vec<Surface>,
    #[serde(skip)]
    survey_count: Option<usize>,
    profiles: Vec<ProfileEntry>,
    datum: Option<Datum>,
}

impl TerrainSnapshot {
    pub(crate) fn load_site(&mut self, book: &formo_core::model::survey::Book) {
        self.survey_count = Some(book.surveys.len());
        self.datum = book.datum.map(|d| Datum {
            zone: d.zone,
            northern: d.northern,
        });
        self.profiles = book
            .routes
            .iter()
            .filter_map(|r| {
                Some(ProfileEntry {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    terrain_id: r.terrain_id.clone()?,
                })
            })
            .collect();
    }
    pub(crate) fn add_surface(
        &mut self,
        id: &str,
        name: &str,
        visible: bool,
        display: formo_core::model::terrain::Display,
        book: &formo_core::model::survey::Book,
    ) {
        let source = display.survey.and_then(|i| book.surveys.get(i));
        self.surfaces.push(Surface {
            id: id.to_owned(),
            name: name.to_owned(),
            visible,
            show_contours: display.show_contours,
            spacing: display.spacing,
            source: source.map_or_else(String::new, |s| s.source.clone()),
            points: source.map_or(0, |s| s.points.len()),
        });
    }
}
#[derive(Clone, Deserialize)]
struct Surface {
    id: String,
    name: String,
    source: String,
    points: usize,
    show_contours: bool,
    spacing: f64,
    visible: bool,
}

#[derive(Clone, Deserialize)]
struct ProfileEntry {
    id: String,
    name: String,
    terrain_id: String,
}

#[derive(Clone, Copy, Deserialize)]
struct Datum {
    zone: u8,
    northern: bool,
}

#[derive(Deserialize)]
struct Profile {
    id: String,
    name: String,
    length: f64,
    complete: bool,
    #[serde(default)]
    survey: bool,
    samples: Vec<Sample>,
    #[serde(skip)]
    csv: Option<Vec<u8>>,
}

impl Profile {
    fn from_native(p: formo_core::model::survey::Profile) -> Self {
        let csv = Some(p.csv().into_bytes());
        let samples = p
            .samples
            .into_iter()
            .map(|s| Sample {
                station: s.station,
                elevation: s.elevation,
                point: s.elevation.map(|z| {
                    [
                        s.xy[0] as f32,
                        s.xy[1] as f32,
                        (z - p.altitude.unwrap_or_default()) as f32,
                    ]
                }),
            })
            .collect::<Vec<_>>();
        Self {
            id: p.id,
            name: p.name,
            length: p.length,
            complete: samples.iter().all(|s| s.elevation.is_some()),
            survey: p.altitude.is_some(),
            samples,
            csv,
        }
    }
}

#[derive(Deserialize)]
struct Sample {
    station: f64,
    elevation: Option<f64>,
    point: Option<[f32; 3]>,
}

#[derive(Clone, Copy)]
struct Import {
    utm: bool,
    zone: u8,
    northern: bool,
}

impl Default for Import {
    fn default() -> Self {
        Self {
            utm: false,
            zone: 18,
            northern: false,
        }
    }
}

enum Event {
    Picked(
        String,
        Option<String>,
        Import,
        Result<Option<PickedFile>, String>,
    ),
    Profile(u64, Result<Profile, String>),
    Csv(String, String, Result<Vec<u8>, String>),
    Saved(String, Result<Option<PathBuf>, String>),
}

#[path = "terrain_sculpt.rs"]
mod sculpt;
use sculpt::Sculpt;

pub(super) struct Terrain {
    sculpt: Sculpt,
    snapshot: TerrainSnapshot,
    selected: Option<String>,
    selected_profile: Option<String>,
    interval_drag: Option<(String, f64)>,
    profile: Option<Profile>,
    pending_profile: bool,
    revision: u64,
    import: Option<Import>,
    picking: bool,
    saving: bool,
    fit_import: bool,
    placing: bool,
    start: Option<[f64; 3]>,
    graph_hover: Option<usize>,
    message: Option<String>,
    sender: Sender<Event>,
    receiver: Receiver<Event>,
}

impl Default for Terrain {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            snapshot: TerrainSnapshot::default(),
            sculpt: Default::default(),
            selected: None,
            selected_profile: None,
            interval_drag: None,
            profile: None,
            pending_profile: false,
            revision: 0,
            import: None,
            picking: false,
            saving: false,
            fit_import: false,
            placing: false,
            start: None,
            graph_hover: None,
            message: None,
            sender,
            receiver,
        }
    }
}

impl Terrain {
    pub(super) fn apply(&mut self, snapshot: TerrainSnapshot, replaced: bool) {
        if replaced {
            // Disconnect old pickers and exports even if the user switches
            // back to the same session before a callback arrives.
            *self = Self::default();
        }
        self.interval_drag = None;
        let previous_surface = self.selected.clone();
        let new_route = snapshot.profiles.iter().rev().find(|candidate| {
            !self
                .snapshot
                .profiles
                .iter()
                .any(|previous| candidate.id == previous.id)
        });
        let new_surface = snapshot.surfaces.iter().rev().find(|candidate| {
            !self
                .snapshot
                .surfaces
                .iter()
                .any(|previous| candidate.id == previous.id)
        });
        if let Some(route) = new_route.filter(|_| !replaced) {
            self.selected = Some(route.terrain_id.clone());
            self.selected_profile = Some(route.id.clone());
        } else if let Some(added) = new_surface.filter(|_| !replaced) {
            self.selected = Some(added.id.clone());
            // A pasted terrain can refer to an existing survey. Only adding
            // a new survey warrants framing the import in the native view.
            self.fit_import = !added.source.is_empty()
                && snapshot.survey_count.is_none_or(|n| n > self.snapshot.survey_count.unwrap_or(0));
        } else if !snapshot
            .surfaces
            .iter()
            .any(|item| Some(&item.id) == self.selected.as_ref())
        {
            self.selected = snapshot.surfaces.last().map(|surface| surface.id.clone());
        }
        self.snapshot = snapshot;
        self.validate_profile(previous_surface != self.selected);
        self.invalidate_profile();
    }

    fn validate_profile(&mut self, surface_changed: bool) {
        if !self.snapshot.profiles.iter().any(|item| {
            Some(&item.id) == self.selected_profile.as_ref()
                && Some(&item.terrain_id) == self.selected.as_ref()
        }) {
            // Deleting the active profile must not redirect export or a
            // subsequent delete to a different route on the same terrain.
            if !surface_changed {
                self.selected_profile = None;
                return;
            }
            self.selected_profile = self
                .snapshot
                .profiles
                .iter()
                .rev()
                .find(|item| Some(&item.terrain_id) == self.selected.as_ref())
                .map(|item| item.id.clone());
        }
    }

    fn invalidate_profile(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.profile = None;
        self.pending_profile = false;
        self.graph_hover = None;
    }

    fn surface(&self) -> Option<&Surface> {
        self.snapshot
            .surfaces
            .iter()
            .find(|item| Some(&item.id) == self.selected.as_ref())
    }
}

fn deliver(tx: &Sender<Event>, ctx: &Context, event: Event) {
    if tx.send(event).is_ok() {
        ctx.request_repaint();
    }
}

#[test]
fn replacing_terrain_disconnects_pending_survey_pickers() {
    let mut terrain = Terrain::default();
    let old = terrain.sender.clone();
    terrain.picking = true;
    terrain.apply(TerrainSnapshot::default(), true);
    assert!(!terrain.picking);
    let event = Event::Picked("project".into(), None, Import::default(), Ok(None));
    assert!(old.send(event).is_err());
}

impl Workbench {
    // Follow an explicit pick once. A manual choice in the terrain panel
    // must survive subsequent frames and edits with an unchanged selection.
    pub(super) fn follow_terrain_pick(&mut self) {
        let [id] = self.selected.as_slice() else { return };
        if self.is_native() && self.edit_path.is_empty() && self.hidden_selection.is_empty()
            && self.terrain.selected.as_ref() != Some(id)
            && self.terrain.snapshot.surfaces.iter().any(|s| &s.id == id && s.visible)
        {
            self.choose_terrain(id.clone());
        }
    }

    fn choose_terrain(&mut self, id: String) {
        self.terrain.selected = Some(id);
        self.terrain.interval_drag = None;
        self.terrain.validate_profile(true);
        self.terrain.invalidate_profile();
        self.cancel_terrain_placement();
    }

    pub(super) fn terrain_group(&self, id: &str) -> bool {
        self.terrain.snapshot.surfaces.iter().any(|surface| surface.id == id)
    }

    pub(super) fn terrain_removal_error(&self, id: &str) -> Option<&'static str> {
        let snapshot = &self.terrain.snapshot;
        snapshot.surfaces.iter().find(|s| s.id == id)?;
        if snapshot.profiles.iter().any(|p| p.terrain_id == id) {
            return Some(self.t(
                "This terrain has a linked profile. Review the profile before removing the terrain.",
                "这块地形仍关联纵断面，无法移除。请先在地形面板核对剖面。",
            ));
        }
        None
    }

    pub(super) fn terrain_has_survey(&self, id: &str) -> bool {
        self.terrain.snapshot.surfaces.iter().any(|s| s.id == id && s.points > 0)
    }

    pub(super) fn start_terrain_profile(&mut self, _ctx: &Context) {
        self.panel = Panel::Terrain;
        if self.busy
            || self
                .terrain
                .surface()
                .is_none_or(|surface| !surface.visible)
        {
            return;
        }
        self.set_tool(super::Tool::Select);
        self.cancel_annotation();
        self.cancel_component_placement();
        self.paste_pending = false;
        self.gesture = Gesture::Idle;
        self.terrain.start = None;
        self.terrain.placing = true;
    }

    pub(super) fn cancel_terrain_placement(&mut self) -> bool {
        self.terrain.start = None;
        let active = self.terrain.sculpt.cancel() | self.end_terrain_build();
        std::mem::take(&mut self.terrain.placing) || active
    }

    pub(super) fn terrain_viewport_tool(&self) -> Option<ViewportTool<'static>> {
        if self.panel != Panel::Terrain {
            return None;
        }
        self.terrain
            .sculpt
            .tool()
            .or_else(|| self.terrain.placing.then_some(ViewportTool::GuidePoint))
    }

    pub(super) fn terrain_hint(&self) -> Option<&'static str> {
        if let Some((_, contours, _)) = self.recent_terrain_build() {
            return Some(if contours {
                self.t("Type a cell size, or 0 for automatic spacing. Esc finishes.",
                    "输入格距，0 为自动。按 Esc 结束。")
            } else {
                self.t("Type the longest rim edge in plan, or 0 for no limit. Esc finishes.",
                    "输入外缘最长边的水平长度，0 为不限。按 Esc 结束。")
            });
        }
        if self.panel == Panel::Terrain
            && let Some(message) = self.terrain.sculpt.hint(self.chinese)
        {
            if matches!(self.terrain.sculpt.tool(), Some(ViewportTool::TerrainLift(_)))
                && !self.viewport.terrain_lift_available()
            {
                return Some(self.t(
                    "Orbit to see the height, or type a value.",
                    "请环绕到能看到高度的角度，或直接输入数值。",
                ));
            }
            return Some(message);
        }
        (self.terrain.placing && self.panel == Panel::Terrain).then(|| {
            if self.terrain.start.is_some() {
                self.t(
                    "Click the end of the terrain profile.",
                    "单击地形剖面的终点。",
                )
            } else {
                self.t(
                    "Click the start of the terrain profile.",
                    "单击地形剖面的起点。",
                )
            }
        })
    }

    pub(super) fn accept_terrain_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        if self.panel == Panel::Terrain && self.terrain.sculpt.active() {
            self.sculpt_click(ctx, response);
            return true;
        }
        if !self.terrain.placing || self.panel != Panel::Terrain {
            return false;
        }
        if let Some(point) = response.point.filter(|_| response.clicked) {
            let position = response
                .anchor
                .map(|a| a.position)
                .unwrap_or_else(|| point.position.map(f64::from));
            if let Some(start) = self.terrain.start {
                if (start[0] - position[0]).hypot(start[1] - position[1]) > 1e-4
                    && let Some(id) = self.terrain.selected.clone()
                {
                    self.cancel_terrain_placement();
                    self.edit(ctx, json!({"op":"terrain_profile_add", "terrain_id":id, "points":[start, position]}));
                }
            } else {
                self.terrain.start = Some(position);
            }
        }
        true
    }

    pub(super) fn draw_terrain_route(&self, ui: &Ui, response: &ViewportResponse) {
        if self.panel != Panel::Terrain {
            return;
        }
        if self.terrain.sculpt.active() {
            self.paint_sculpt(ui, response);
            return;
        }
        if self.terrain.placing {
            if let Some(start) = self.terrain.start {
                let end = response.point.map(|point| point.position);
                self.viewport.draw_terrain_overlay(
                    ui.painter(),
                    &[Some(start.map(|x| x as f32)), end],
                    None,
                    None,
                );
            }
            return;
        }
        if let Some(profile) = &self.terrain.profile {
            let points = profile
                .samples
                .iter()
                .map(|sample| sample.point)
                .collect::<Vec<_>>();
            let marker = self.terrain.graph_hover.and_then(|index| points[index]);
            self.viewport.draw_terrain_overlay(
                ui.painter(),
                &points,
                marker,
                profile.name.split_once('–'),
            );
        }
    }

    pub(super) fn poll_terrain(&mut self, ctx: &Context) {
        self.terrain_import_dialog(ctx);
        if self.panel != Panel::Terrain {
            self.cancel_terrain_placement();
        }
        if std::mem::take(&mut self.terrain.fit_import) {
            self.viewport.fit();
            self.current_view = None;
        }
        while let Ok(event) = self.terrain.receiver.try_recv() {
            match event {
                Event::Picked(session, base, options, result)
                    if Some(&session) == self.session.as_ref() =>
                {
                    self.terrain.picking = false;
                    // The datum or north angle may have changed during file selection.
                    if base.as_deref() != self.modeling.revision() {
                        continue;
                    }
                    match result {
                        Ok(Some(file)) => self.upload_terrain(ctx, options, file),
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
                Event::Profile(revision, result) if revision == self.terrain.revision => {
                    match result {
                        Ok(profile)
                            if Some(&profile.id) == self.terrain.selected_profile.as_ref() =>
                        {
                            self.terrain.profile = Some(profile)
                        }
                        Ok(_) => {}
                        Err(error) => self.terrain.message = Some(error),
                    }
                }
                Event::Csv(session, name, result) if Some(&session) == self.session.as_ref() => {
                    match result {
                        Ok(bytes) => {
                            let tx = self.terrain.sender.clone();
                            let ctx = ctx.clone();
                            api::save_artifact(
                                name,
                                None,
                                "Terrain profile CSV",
                                "csv",
                                bytes,
                                self.export_protected_paths(),
                                move |result| deliver(&tx, &ctx, Event::Saved(session, result)),
                            );
                        }
                        Err(error) => {
                            self.terrain.saving = false;
                            self.error = Some(error);
                        }
                    }
                }
                Event::Saved(session, result) if Some(&session) == self.session.as_ref() => {
                    self.terrain.saving = false;
                    match result {
                        Ok(Some(path)) => self.terrain.message = Some(path.display().to_string()),
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
                _ => {}
            }
        }
        if self.panel != Panel::Terrain || self.busy || self.terrain.pending_profile {
            return;
        }
        let Some(id) = &self.terrain.selected_profile else {
            return;
        };
        if let Some(projects) = self.native.clone() {
            let (Some(session), Some(base)) = (
                self.session.clone(),
                self.modeling.revision().map(str::to_owned),
            ) else {
                return;
            };
            let revision = self.terrain.revision;
            let id = id.clone();
            let ctx = ctx.clone();
            let tx = self.terrain.sender.clone();
            self.terrain.pending_profile = true;
            std::thread::spawn(move || {
                let result = projects
                    .terrain_profile(&session, &base, &id)
                    .map(Profile::from_native);
                deliver(&tx, &ctx, Event::Profile(revision, result));
            });
            return;
        }
        let Some(url) =
            self.session_url(&format!("terrain-profile?id={}", urlencoding::encode(id)))
        else {
            return;
        };
        let revision = self.terrain.revision;
        self.terrain.pending_profile = true;
        let tx = self.terrain.sender.clone();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |result| {
            let result = result.and_then(|payload| {
                serde_json::from_slice(&payload).map_err(|error| error.to_string())
            });
            deliver(&tx, &ctx, Event::Profile(revision, result));
        });
    }

    fn terrain_import_dialog(&mut self, ctx: &Context) {
        let Some(mut options) = self.terrain.import.take() else {
            return;
        };
        let mut choose = false;
        let mut cancel = false;
        let result = chrome::modal(ctx, "import-survey-csv", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 450.0));
            chrome::dialog_title(ui, self.t("Import Survey Points", "导入测量点"));
            ui.label(self.t(
                "CSV columns are point, northing, easting, elevation and optional description.",
                "CSV 列依次为点号、北坐标、东坐标、高程及可选描述。",
            ));
            ui.radio_value(
                &mut options.utm,
                false,
                self.t("Local metres", "本地米制坐标"),
            );
            ui.radio_value(&mut options.utm, true, self.t("UTM survey", "UTM 测量坐标"));
            if options.utm {
                if let Some(datum) = self.terrain.snapshot.datum {
                    options.zone = datum.zone;
                    options.northern = datum.northern;
                    ui.label(format!(
                        "UTM {}{}",
                        datum.zone,
                        if datum.northern { "N" } else { "S" }
                    ));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(self.t("UTM zone", "UTM 分区"));
                        ui.add(egui::DragValue::new(&mut options.zone).range(1..=60));
                        ui.radio_value(&mut options.northern, true, self.t("North", "北半球"));
                        ui.radio_value(&mut options.northern, false, self.t("South", "南半球"));
                    });
                }
            }
            chrome::dialog_footer(ui, |ui| {
                choose = ui
                    .add(chrome::dialog_primary(self.t("Choose CSV…", "选择 CSV…")))
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if choose && let Some(session) = self.session.clone() {
            self.terrain.picking = true;
            let base = self.modeling.revision().map(str::to_owned);
            let tx = self.terrain.sender.clone();
            let ctx = ctx.clone();
            api::pick_bytes("Survey points", &["csv", "txt"], move |result| {
                deliver(&tx, &ctx, Event::Picked(session, base, options, result))
            });
        } else if !cancel && !result.should_close() {
            self.terrain.import = Some(options);
        }
    }

    fn upload_terrain(&mut self, ctx: &Context, options: Import, file: PickedFile) {
        if self.is_native() {
            if self.busy || !self.edit_path.is_empty() {
                self.error = Some(
                    self.t(
                        "Return to the root to import a survey.",
                        "请先回到外层再导入测量点。",
                    )
                    .into(),
                );
                return;
            }
            if file.bytes.len() > 1_048_576 {
                self.error = Some(
                    self.t("Use a survey file up to 1 MiB.", "测量文件不能超过 1 MiB。")
                        .into(),
                );
                return;
            }
            let Ok(csv) = String::from_utf8(file.bytes) else {
                self.error = Some(
                    self.t(
                        "Choose a UTF-8 survey CSV.",
                        "请选择 UTF-8 编码的测量文件。",
                    )
                    .into(),
                );
                return;
            };
            let mut request = formo_api::Request::new(formo_api::Action::Apply);
            request.steps.push(formo_api::Step::Terrain {
                edit: formo_api::TerrainEdit::ImportSurvey {
                    name: file.name,
                    csv,
                    zone: options.utm.then_some(options.zone),
                    northern: options.utm.then_some(options.northern),
                },
            });
            self.cancel_terrain_placement();
            self.set_tool(super::Tool::Select);
            self.submit_native(
                ctx,
                request,
                Update::Edited {
                    select_result: true,
                    line: false,
                },
            );
            return;
        }
        let reference = if options.utm { "utm" } else { "local" };
        let operation = format!(
            "terrain-import?name={}&coordinates={reference}&zone={}&northern={}",
            urlencoding::encode(&file.name),
            options.zone,
            options.northern
        );
        if let Some(url) = self.session_url(&operation).filter(|_| !self.busy) {
            self.begin();
            self.modeling.snapshot(
                Request::upload(url, file.bytes),
                Update::Edited {
                    select_result: true,
                    line: false,
                },
                self.client.0.clone(),
                ctx.clone(),
            );
        }
    }

    #[cfg(test)]
    pub(super) fn test_survey_file(&mut self, ctx: &Context, csv: &str, utm: bool) {
        self.test_queue_survey_file(ctx, csv, utm);
        self.poll_terrain(ctx);
    }

    #[cfg(test)]
    pub(super) fn test_queue_survey_file(&mut self, ctx: &Context, csv: &str, utm: bool) {
        self.panel = Panel::Terrain;
        self.terrain.picking = true;
        let session = self.session.clone().unwrap();
        let input = PickedFile {
            name: "survey.csv".into(),
            bytes: csv.as_bytes().to_vec(),
            path: None,
        };
        deliver(
            &self.terrain.sender,
            ctx,
            Event::Picked(
                session,
                self.modeling.revision().map(str::to_owned),
                Import {
                    utm,
                    ..Default::default()
                },
                Ok(Some(input)),
            ),
        );
    }

    #[cfg(any(test, feature = "qa-benchmark"))]
    pub(super) fn test_profile(&self) -> Option<(&str, &[u8])> {
        let p = self.terrain.profile.as_ref()?;
        Some((&p.id, p.csv.as_deref()?))
    }

    pub(super) fn terrain_panel(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        if self.is_native() {
            ui.label(RichText::new(self.t("Terrain", "地形")).strong().size(17.0));
            ui.add_space(10.);
            if !self.edit_path.is_empty() {
                ui.label(self.t(
                    "Leave the group to use terrain tools.",
                    "请先退出组编辑，再使用地形工具。",
                ));
                return;
            }
            self.site_panel(ui);
        } else {
            self.site_panel(ui);
            ui.label(RichText::new(self.t("Terrain", "地形")).strong().size(17.0));
            ui.add_space(10.0);
        }
        ui.add_enabled_ui(self.session.is_some() && !self.busy && !self.terrain.picking, |ui| {
            self.sculpt_palette(ui);
            let surface = self.terrain.surface().cloned();
            if self.is_native(){
                ui.label(self.terrain_hint().unwrap_or_else(||self.t("Draw a grid or build from selected edges and guide points.","绘制网格，或从所选边线和辅助点生成地形。")));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                ui.label(self.t("Source", "来源"));
                if let Some(surface) = &surface {
                    ui.label(if surface.source.is_empty() { surface.name.as_str() } else { surface.source.as_str() });
                }
                if ui.link(self.t("Import survey points…", "导入测量点…")).clicked() {
                    self.terrain.import = Some(Import::default());
                    ui.ctx().request_repaint();
                }
            });
            if !self.is_native() && let Some(id) = self.selected.first().filter(|id| self.selected.len() == 1 && self.objects.iter().any(|object| &object.id == *id && object.kind == "group"))
                && self.terrain.snapshot.surfaces.iter().all(|surface| surface.id != *id)
                && ui.button(self.t("Use selected surface", "使用选中曲面")).clicked()
            { self.edit(ui.ctx(), json!({"op":"terrain_use_selection", "id":id})); }
            let Some(surface) = surface else { return; };
            let surfaces = &self.terrain.snapshot.surfaces;
            if surfaces.len() > 1 {
                // Copies can share a display name. Number the menu only,
                // keeping the saved names and the actual selection IDs intact.
                let label = |i: usize| format!("{} · {}", i + 1, surfaces[i].name);
                let Some(active) = surfaces.iter().position(|s| s.id == surface.id) else { return };
                let mut selected = active;
                chrome::combo_box("terrain-surfaces").selected_text(label(active)).show_ui(ui, |ui| {
                    for i in 0..surfaces.len() {
                        chrome::combo_option(ui, &mut selected, i, label(i));
                    }
                });
                if selected != active {
                    self.choose_terrain(surfaces[selected].id.clone());
                    return;
                }
            }
            if surface.points > 0 { ui.small(format!("{} {}", surface.points, self.t("survey points", "个测量点"))); }
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(RichText::new(self.t("Contour Lines", "等高线")).strong());
            let mut shown = surface.show_contours;
            let show = ui.checkbox(&mut shown, self.t("Show", "显示"));
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-terrain-show"), show.rect.center()));
            if show.changed() {
                self.edit(ui.ctx(), json!({"op":"terrain_settings", "terrain_id":surface.id, "show_contours":shown}));
            }
            let mut spacing=self.terrain.interval_drag.as_ref().filter(|(id,_)|id==&surface.id).map_or(surface.spacing,|(_,d)|*d);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                ui.label(self.t("Contour interval", "等高距"));
                let response = ui.add(egui::DragValue::new(&mut spacing).speed(0.05).range(0.001..=1e6).suffix(" m"));
                if response.dragged() {
                    self.terrain.interval_drag=Some((surface.id.clone(),spacing));
                }else if response.changed()||response.drag_stopped() {
                    self.terrain.interval_drag=None;
                    if spacing==surface.spacing{return}
                    self.edit(ui.ctx(), json!({"op":"terrain_settings", "terrain_id":surface.id, "spacing":spacing}));
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            self.terrain_profile_controls(ui, &surface);
        });
        if let Some(text) = &self.terrain.message {
            ui.small(text);
        }
    }

    fn terrain_profile_controls(&mut self, ui: &mut Ui, surface: &Surface) {
        let mut selected = self.terrain.selected_profile.clone();
        let label = self
            .terrain
            .snapshot
            .profiles
            .iter()
            .find(|item| Some(&item.id) == selected.as_ref())
            .map_or(self.t("No profile", "无剖面"), |item| item.name.as_str());
        let options = self
            .terrain
            .snapshot
            .profiles
            .iter()
            .filter(|item| item.terrain_id == surface.id);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            ui.label(self.t("Profile", "剖面"));
            chrome::combo_box("terrain-routes")
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for option in options {
                        chrome::combo_option(
                            ui,
                            &mut selected,
                            Some(option.id.clone()),
                            &option.name,
                        );
                    }
                });
        });
        if self.terrain.selected_profile != selected {
            self.terrain.selected_profile = selected.clone();
            self.terrain.invalidate_profile();
        }
        if ui
            .add_enabled(
                surface.visible,
                egui::Button::new(self.t("Draw profile", "绘制剖面")),
            )
            .clicked()
        {
            self.start_terrain_profile(ui.ctx());
        }
        if let Some(id) = selected {
            if ui
                .add_enabled(
                    !self.terrain.saving
                        && self.terrain.profile.as_ref().is_some_and(|profile| {
                            profile
                                .samples
                                .iter()
                                .any(|sample| sample.elevation.is_some())
                        }),
                    egui::Button::new(self.t("Export Profile CSV", "导出剖面 CSV")),
                )
                .clicked()
            {
                self.export_terrain_csv(ui.ctx(), &id);
            }
            if ui
                .small_button(self.t("Delete profile", "删除剖面"))
                .clicked()
            {
                if self.is_native() {
                    if let Some(r) = self.terrain.snapshot.profiles.iter().find(|r| r.id == id) {
                        self.request_profile_removal(id, r.name.clone());
                    }
                } else {
                    self.edit(ui.ctx(), json!({"op":"terrain_profile_remove", "id":id}));
                }
            }
        }
    }

    fn export_terrain_csv(&mut self, ctx: &Context, id: &str) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.is_native() {
            if let Some(profile) = self.terrain.profile.as_ref().filter(|p| p.id == id)
                && let Some(bytes) = &profile.csv
            {
                self.terrain.saving = true;
                deliver(
                    &self.terrain.sender,
                    ctx,
                    Event::Csv(session, format!("{}.csv", profile.name), Ok(bytes.clone())),
                );
            }
            return;
        }
        let Some(url) = self.session_url(&format!(
            "terrain-profile-csv?id={}",
            urlencoding::encode(id)
        )) else {
            return;
        };
        let name = self
            .terrain
            .profile
            .as_ref()
            .map_or("Profile", |profile| profile.name.as_str());
        let name = format!("{name}.csv");
        self.terrain.saving = true;
        let tx = self.terrain.sender.clone();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |result| {
            deliver(&tx, &ctx, Event::Csv(session, name, result))
        });
    }

    pub(super) fn terrain_dock(&mut self, ctx: &Context) {
        if self.panel != Panel::Terrain || self.terrain.selected_profile.is_none() {
            return;
        }
        let heading = self.t("Terrain Profile", "地形剖面");
        let empty = self.t(
            "No elevations in the visible survey surface.",
            "可见测量曲面没有剖面高程。 ",
        );
        let missing = self.t(
            "Gaps lie outside the surveyed surface.",
            "断点位于测量曲面以外。 ",
        );
        let loading = self.t("Calculating profile…", "正在生成剖面…");
        let survey = self.t("Survey elevation", "测量高程");
        let local = self.t("Local elevation", "本地高程");
        egui::TopBottomPanel::bottom("terrain-profile-graph")
            .exact_height((ctx.content_rect().height() * 0.25).clamp(140.0, 215.0))
            .frame(egui::Frame::new().fill(chrome::context_colors(ctx).paper).inner_margin(12.0))
            .show(ctx, |ui| {
                let Some(profile) = self.terrain.profile.as_ref() else {
                    ui.label(self.terrain.message.as_deref().unwrap_or(loading));
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(heading).strong().size(15.0));
                    ui.label(&profile.name);
                    ui.label(format!(
                        "{} {:.1} m",
                        if self.chinese { "长度" } else { "Length" },
                        profile.length
                    ));
                    let valid = profile.samples.iter().filter(|s| s.elevation.is_some()).count();
                    let count = if self.chinese {
                        format!("{valid} 个有效采样点")
                    } else if valid == 1 {
                        "1 valid sample".to_owned()
                    } else {
                        format!("{valid} valid samples")
                    };
                    ui.label(RichText::new(count).color(chrome::colors(ui).muted)).on_hover_text(self.t(
                        "Dots show sampled elevations. The line can miss peaks or dips between samples.",
                        "圆点表示采样高程。连线可能略过采样点之间的峰谷。",
                    ));
                    if !profile.complete {
                        ui.label(RichText::new(missing).color(chrome::colors(ui).muted));
                    }
                    ui.label(
                        RichText::new(if profile.survey { survey } else { local }).color(chrome::colors(ui).muted),
                    );
                });
                self.terrain.graph_hover = profile_plot(ui, profile, empty);
            });
    }
}

fn profile_plot(ui: &mut Ui, profile: &Profile, empty: &str) -> Option<usize> {
    let (low, high) = profile
        .samples
        .iter()
        .filter_map(|sample| sample.elevation)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    if !low.is_finite() || !high.is_finite() || profile.length <= 0.0 {
        ui.label(empty);
        return None;
    }
    let (low, high, step) = elevation_axis(low, high);
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(
            ui.available_width(),
            ui.available_height().clamp(90.0, 164.0),
        ),
        Sense::hover(),
    );
    let chart = Rect::from_min_max(
        rect.min + Vec2::new(65.0, 12.0),
        rect.max - Vec2::new(48.0, 30.0),
    );
    let pos = |station: f64, z: f64| {
        Pos2::new(
            chart.left() + (station / profile.length) as f32 * chart.width(),
            chart.bottom() - ((z - low) / (high - low)) as f32 * chart.height(),
        )
    };
    let painter = ui.painter();
    let colors = chrome::colors(ui);
    let grid = Stroke::new(1.0_f32, colors.line);
    let axis = Stroke::new(1.0_f32, colors.ink);
    let fill = colors.marker.gamma_multiply(0.12);
    for i in 0..=((high - low) / step).round().min(12.0) as u8 {
        let z = low + f64::from(i) * step;
        let a = pos(0.0, z);
        painter.line_segment([a, pos(profile.length, z)], grid);
        painter.text(
            a - Vec2::new(8.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{z:.2} m"),
            FontId::proportional(12.0),
            colors.ink,
        );
    }
    for fraction in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let station = profile.length * fraction;
        let a = pos(station, low);
        painter.line_segment([a, a + Vec2::new(0.0, 5.0)], axis);
        painter.text(
            a + Vec2::new(0.0, 7.0),
            Align2::CENTER_TOP,
            format!("{station:.1} m"),
            FontId::proportional(12.0),
            colors.ink,
        );
    }
    for run in profile
        .samples
        .split(|sample| sample.elevation.is_none())
        .filter(|run| run.len() > 1)
    {
        let positions = run
            .iter()
            .filter_map(|sample| sample.elevation.map(|z| pos(sample.station, z)))
            .collect::<Vec<_>>();
        for pair in positions.windows(2) {
            painter.add(Shape::convex_polygon(
                vec![
                    pair[0],
                    pair[1],
                    Pos2::new(pair[1].x, chart.bottom()),
                    Pos2::new(pair[0].x, chart.bottom()),
                ],
                fill,
                Stroke::NONE,
            ));
        }
        painter.add(Shape::line(positions, Stroke::new(1.45_f32, colors.ink)));
    }
    painter.line_segment([chart.left_top(), chart.left_bottom()], axis);
    painter.line_segment([chart.left_bottom(), chart.right_bottom()], axis);
    // A valid sample between two gaps has no line segment of its own.
    // Mark every measured station, keeping dense plots legible.
    let pitch = chart.width() / profile.samples.len().max(1) as f32;
    let radius = (pitch * 0.28).clamp(0.85, 2.5);
    for sample in &profile.samples {
        if let Some(z) = sample.elevation {
            painter.circle_filled(pos(sample.station, z), radius, colors.marker);
        }
    }
    let cursor = response
        .hover_pos()
        .filter(|pointer| chart.contains(*pointer))?;
    let station = ((cursor.x - chart.left()) / chart.width()) as f64 * profile.length;
    let index = profile
        .samples
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (a.station - station)
                .abs()
                .total_cmp(&(b.station - station).abs())
        })?
        .0;
    let sample = &profile.samples[index];
    let z = sample.elevation?;
    let marker = pos(sample.station, z);
    painter.circle_filled(marker, 4., colors.marker);
    response.on_hover_text(format!("{:.3} m / {z:.3} m", sample.station));
    Some(index)
}

fn elevation_axis(low: f64, high: f64) -> (f64, f64, f64) {
    let target = ((high - low) * 0.25).max(0.01);
    let power = 10.0_f64.powf(target.log10().floor());
    let step = power
        * [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .find(|factor| factor * power >= target)
            .unwrap_or(10.0);
    let bottom = (low / step).floor() * step;
    let top = ((high / step).ceil() * step).max(bottom + step);
    (bottom, top, step)
}

#[test]
fn terrain_profile_marks_isolated_samples_without_bridging_gaps() {
    let profile = Profile {
        id: "route".into(),
        name: "A".into(),
        length: 3.,
        complete: false,
        survey: false,
        samples: [Some(0.6), None, Some(0.3), Some(0.)]
            .into_iter()
            .enumerate()
            .map(|(n, elevation)| Sample { station: n as f64, elevation, point: None })
            .collect(),
        csv: None,
    };
    let ctx = Context::default();
    for (interface_theme, accent) in [
        (chrome::InterfaceTheme::Light, chrome::Accent::Orange),
        (chrome::InterfaceTheme::Dark, chrome::Accent::Blue),
    ] {
        chrome::apply_appearance(
            &ctx,
            crate::viewport::NavigationPreferences {
                interface_theme,
                accent,
                ..Default::default()
            },
        );
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800., 220.))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(profile_plot(ui, &profile, "empty"), None);
                });
            },
        );
        let marker = chrome::context_colors(&ctx).marker;
        let dots: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Circle(c) if c.fill == marker => Some(c.center),
                _ => None,
            })
            .collect();
        assert_eq!(dots.len(), 3);
        assert!((dots[1].x - dots[0].x - 2. * (dots[2].x - dots[1].x)).abs() < 0.01);
        let runs: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(path) if !path.closed => Some(path.points.as_slice()),
                _ => None,
            })
            .collect();
        assert_eq!(runs, [&dots[1..]]);
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Path(path) if path.closed && path.fill == marker.gamma_multiply(0.12))
        }));
    }
}

#[test]
fn removing_the_selected_profile_never_selects_its_neighbour() {
    let snapshot = |ids: &[&str]| TerrainSnapshot {
        survey_count: Some(0),
        surfaces: vec![Surface {
            id: "hill".into(),
            name: "Hill".into(),
            source: String::new(),
            points: 0,
            show_contours: true,
            spacing: 1.0,
            visible: true,
        }],
        profiles: ids.iter().map(|&id| ProfileEntry {
            id: id.into(),
            name: id.into(),
            terrain_id: "hill".into(),
        }).collect(),
        datum: None,
    };
    let mut terrain = Terrain::default();
    terrain.apply(snapshot(&["A", "B", "C"]), true);
    terrain.selected_profile = Some("B".into());
    terrain.apply(snapshot(&["B", "C"]), false);
    assert_eq!(terrain.selected_profile.as_deref(), Some("B"));
    terrain.pending_profile = true;
    let revision = terrain.revision;
    terrain.apply(snapshot(&["C"]), false);
    assert_ne!(terrain.revision, revision);
    assert!(!terrain.pending_profile);
    assert!(terrain.selected_profile.is_none());
    terrain.apply(snapshot(&["C"]), false);
    assert!(terrain.selected_profile.is_none());
    terrain.apply(snapshot(&["B", "C"]), false);
    assert_eq!(terrain.selected_profile.as_deref(), Some("B"));
}
