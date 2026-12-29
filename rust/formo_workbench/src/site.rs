use std::sync::mpsc::{self, Receiver, Sender};

use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{
    self, Align2, Color32, Context, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui,
    Vec2,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Workbench, inspector::field_row};
#[path = "site_trace.rs"]
mod trace;
use crate::{
    api,
    chrome,
};

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Snapshot {
    default: [f64; 2],
    origin: Option<Coordinates>,
    capture: Option<Capture>,
    points: usize,
    paths: usize,
    eraser_ids: Vec<Option<String>>,
    #[serde(skip)]
    native: Option<(String, Overlays)>,
    #[serde(skip)]
    path_ids: Vec<String>,
    #[serde(skip)]
    datum: Option<formo_core::model::survey::Datum>,
    #[serde(skip)]
    north: f64,
}

impl Snapshot {
    pub(crate) fn native(
        book: &formo_core::model::survey::Book,
        revision: &Option<String>,
        north: f64,
    ) -> Self {
        let mut points = book
            .surveys
            .iter()
            .flat_map(|s| {
                s.points.iter().map(|p| GeoPoint {
                    position: s.local(p, book.datum).map(|x| x as f32),
                    name: p.name.clone(),
                })
            })
            .collect::<Vec<_>>();
        points.extend(book.markers.iter().map(|m| GeoPoint {
            name: m.name.clone(),
            position: m.position.map(|v| v as f32),
        }));
        let origin = book.datum.map(|grid| {
            Coordinates::native(formo_core::model::survey::Coordinates {
                local: Some([0.; 3]),
                grid: Some(grid),
                latlon: grid.latlon(),
            })
        });
        let mut path_ids = Vec::new();
        let paths = book
            .routes
            .iter()
            .filter(|r| r.terrain_id.is_none())
            .map(|r| {
                path_ids.push(r.id.clone());
                crate::viewport::SitePath {
                    points: r.points.iter().map(|p| p.map(|x| x as f32)).collect(),
                    closed: r.closed,
                    name: r.name.clone(),
                    eraser_id: Some(format!("path:{}", r.id)),
                }
            })
            .collect::<Vec<_>>();
        Self {
            datum: book.datum,
            north,
            origin,
            points: points.len(),
            paths: paths.len(),
            path_ids,
            native: revision.clone().map(|v| {
                (
                    v,
                    Overlays {
                        points,
                        paths,
                        elevations: Default::default(),
                    },
                )
            }),
            ..Default::default()
        }
    }
    pub(crate) fn surface(&mut self, id: &str, alt: f64) {
        if let Some((_, overlay)) = &mut self.native {
            overlay.elevations.insert(id.into(), alt);
        }
    }
}

#[derive(Clone, Default, Deserialize)]
struct Coordinates {
    lat: Option<f64>,
    lon: Option<f64>,
    zone: Option<u8>,
    northern: Option<bool>,
    easting: Option<f64>,
    northing: Option<f64>,
    local: Option<[f64; 3]>,
    altitude: Option<f64>,
}

impl Coordinates {
    fn native(c: formo_core::model::survey::Coordinates) -> Self {
        Self {
            lat: c.latlon.map(|ll| ll[0]),
            lon: c.latlon.map(|ll| ll[1]),
            zone: c.grid.map(|d| d.zone),
            northern: c.grid.map(|d| d.northern),
            easting: c.grid.map(|d| d.origin[0]),
            northing: c.grid.map(|d| d.origin[1]),
            altitude: c.grid.map(|d| d.origin[2]),
            local: c.local,
        }
    }
}
impl Snapshot {
    fn convert(&self, request: Value, locating: bool) -> Result<Coordinates, String> {
        let position = serde_json::from_value(request).map_err(|e| e.to_string())?;
        formo_core::model::survey::convert(
            position,
            if locating { None } else { self.datum },
            self.north,
        )
        .map(Coordinates::native)
        .map_err(|e| e.message)
    }
}

#[derive(Deserialize)]
struct Capture {
    source: String,
    zoom: u8,
    patches: Vec<[f64; 4]>,
}

#[derive(Deserialize)]
struct Place {
    name: String,
    lat: f64,
    lon: f64,
}

#[derive(Deserialize)]
struct MapImage {
    png: String,
    tiles: [f64; 4],
    zoom: u8,
    source: String,
    attribution: String,
    missing: usize,
    coordinate: Coordinates,
}

struct Map {
    image: TextureHandle,
    info: MapImage,
}

impl Map {
    fn location(&self, map: Rect, point: Pos2) -> [f64; 2] {
        let [x0, y0, width, height] = self.info.tiles;
        let n = f64::from(1_u32 << self.info.zoom);
        let x = x0 + width * f64::from((point.x - map.left()) / map.width());
        let y = y0 + height * f64::from((point.y - map.top()) / map.height());
        let longitude = (x / n * 360.0).rem_euclid(360.0) - 180.0;
        let latitude = (std::f64::consts::PI * (1.0 - 2.0 * y / n))
            .sinh()
            .atan()
            .to_degrees();
        [latitude.clamp(-85.0, 85.0), longitude]
    }

    fn position(&self, map: Rect, [lat, lon]: [f64; 2]) -> Pos2 {
        let [x0, y0, width, height] = self.info.tiles;
        let n = f64::from(1_u32 << self.info.zoom);
        let x = (lon + 180.0) / 360.0 * n;
        // Choose the copy that matches the loaded tile set on either side of the date line.
        let x = x + ((x0 - x) / n).round() * n;
        let y = (1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) * n * 0.5;
        map.min
            + Vec2::new(
                ((x - x0) / width) as f32 * map.width(),
                ((y - y0) / height) as f32 * map.height(),
            )
    }
}

#[derive(Deserialize)]
struct GeoPoint {
    position: [f32; 3],
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Overlays {
    #[serde(default)]
    elevations: std::collections::HashMap<String, f64>,
    points: Vec<GeoPoint>,
    paths: Vec<crate::viewport::SitePath>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Location,
    Point,
    Path,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Wgs,
    Utm,
    Local,
}

struct Draft {
    purpose: Purpose,
    mode: Mode,
    name: String,
    values: [String; 3],
    // Switching display systems is not an edit. Keep the precise source
    // until a coordinate, zone or hemisphere actually changes.
    original_position: Option<Value>,
    zone: u8,
    northern: bool,
    converted: Option<Coordinates>,
    query: String,
    places: Vec<Place>,
    source: String,
    zoom: u8,
    map: Option<Map>,
    capture_mode: bool,
    drag_start: Option<[f64; 2]>,
    bounds: Option<[[f64; 2]; 2]>,
    move_existing: bool,
    nodes: Vec<Value>,
    node_pins: Vec<[f64; 2]>,
    closed: bool,
    waiting: bool,
    error: Option<String>,
}

impl Draft {
    fn geographic(&mut self, [lat, lon]: [f64; 2]) {
        self.mode = Mode::Wgs;
        self.values[0] = format!("{lat:.8}");
        self.values[1] = format!("{lon:.8}");
    }

    fn position(&self) -> Option<Value> {
        self.original_position.clone().or_else(|| self.field_position())
    }

    fn field_position(&self) -> Option<Value> {
        let parse = |text: &str| {
            text.trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        };
        let a = parse(&self.values[0])?;
        let b = parse(&self.values[1])?;
        let c = if self.values[2].trim().is_empty() {
            None
        } else {
            Some(parse(&self.values[2])?)
        };
        Some(match self.mode {
            Mode::Wgs => json!({"mode":"wgs84", "values":[a, b], "altitude":c}),
            Mode::Utm => {
                json!({"mode":"utm", "values":[a, b], "altitude":c, "zone":self.zone, "northern":self.northern})
            }
            Mode::Local => json!({"mode":"local", "values":[a, b, c.unwrap_or(0.0)]}),
        })
    }

    fn latlon(&self) -> Option<[f64; 2]> {
        (self.mode == Mode::Wgs)
            .then(|| Some([self.values[0].parse().ok()?, self.values[1].parse().ok()?]))?
    }
}

enum Event {
    Search(u64, Result<Vec<Place>, String>),
    Convert(u64, Result<Coordinates, String>),
    Preview(u64, Result<(MapImage, egui::ColorImage), String>),
    Overlays(String, Result<Overlays, String>),
}

pub(super) struct Site {
    trace: trace::Trace,
    snapshot: Snapshot,
    draft: Option<Draft>,
    generation: u64,
    show: bool,
    overlays: Option<Overlays>,
    overlay_revision: Option<String>,
    events: (Sender<Event>, Receiver<Event>),
}

impl Default for Site {
    fn default() -> Self {
        Self {
            snapshot: Snapshot::default(),
            trace: Default::default(),
            draft: None,
            generation: 0,
            show: false,
            overlays: None,
            overlay_revision: None,
            events: mpsc::channel(),
        }
    }
}

impl Site {
    pub(super) fn latlon(&self) -> Option<[f64; 2]> {
        let origin = self.snapshot.origin.as_ref()?;
        Some([origin.lat?, origin.lon?])
    }

    pub(super) fn eraser_paths(&self, revision: Option<&str>) -> &[crate::viewport::SitePath] {
        if self.show
            && revision.is_some()
            && self.overlay_revision.as_deref() == revision
            && let Some(overlays) = &self.overlays
        {
            return &overlays.paths;
        }
        &[]
    }

    pub(super) fn apply(&mut self, mut snapshot: Snapshot, replaced: bool) {
        if replaced {
            // Revisions are local to a project. Old overlay responses must
            // never populate a new document with a matching revision.
            self.events = mpsc::channel();
            self.trace = Default::default();
            self.draft = None;
            self.overlays = None;
            self.overlay_revision = None;
        }
        if let Some((revision, overlays)) = snapshot.native.take() {
            if self.overlay_revision.as_ref() != Some(&revision) {
                self.trace.cancel_grab();
            }
            self.overlay_revision = Some(revision);
            self.overlays = Some(overlays);
            if replaced || snapshot.points > self.snapshot.points {
                self.show = snapshot.points > 0 || snapshot.paths > 0;
            }
        }
        self.snapshot = snapshot;
    }
}

#[test]
fn replacing_site_disconnects_old_overlay_responses_even_at_the_same_revision() {
    let mut site = Site::default();
    let old = site.events.0.clone();
    site.apply(Snapshot::default(), true);
    let event = || Event::Overlays("0".into(), Err("stale overlay".into()));
    assert!(old.send(event()).is_err());
    assert!(site.events.0.send(event()).is_ok());
}

impl Workbench {
    pub(super) fn open_site(&mut self, purpose: Purpose) {
        if self.tracing_path() {
            self.set_tool(super::Tool::Select);
        }
        self.site.generation += 1;
        let snapshot = &self.site.snapshot;
        let origin = snapshot.origin.as_ref();
        let mut draft = Draft {
            purpose,
            mode: Mode::Local,
            name: String::new(),
            values: ["0".into(), "0".into(), "0".into()],
            original_position: None,
            zone: origin.and_then(|origin| origin.zone).unwrap_or(18),
            northern: origin.and_then(|origin| origin.northern).unwrap_or(true),
            converted: origin.cloned(),
            query: String::new(),
            places: Vec::new(),
            source: snapshot
                .capture
                .as_ref()
                .map(|capture| capture.source.as_str())
                .filter(|source| matches!(*source, "esri_imagery" | "osm" | "s2cloudless"))
                .unwrap_or("esri_imagery")
                .into(),
            zoom: snapshot
                .capture
                .as_ref()
                .map_or(16, |capture| capture.zoom.clamp(3, 19)),
            map: None,
            capture_mode: false,
            drag_start: None,
            bounds: None,
            move_existing: false,
            nodes: Vec::new(),
            node_pins: Vec::new(),
            closed: false,
            waiting: false,
            error: None,
        };
        if purpose == Purpose::Location {
            let location = origin
                .and_then(|origin| Some([origin.lat?, origin.lon?]))
                .unwrap_or(snapshot.default);
            draft.geographic(location);
            draft.values[2].clear();
            if self.is_native() {
                if let Some(grid) = snapshot.datum {
                    draft.mode = Mode::Utm;
                    draft.values = grid.origin.map(|v| v.to_string());
                } else {
                    draft.values = Default::default();
                }
            }
        }
        self.site.draft = Some(draft);
    }

    pub(super) fn site_modal(&self) -> bool {
        self.site.draft.is_some()
    }

    pub(super) fn site_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new(self.t("Project Location", "项目位置")).strong());
        if let Some(origin) = &self.site.snapshot.origin
            && let (Some(lat), Some(lon)) = (origin.lat, origin.lon)
        {
            ui.label(format!("{lat:.6}°, {lon:.6}°"));
        }
        if let Some(capture) = &self.site.snapshot.capture
            && let Some([_, _, width, height]) = capture.patches.first().copied()
        {
            ui.label(format!(
                "{} {:.0} × {:.0} m",
                self.t("Map capture", "底图范围"),
                width * 2.0,
                height * 2.0
            ));
        }
        ui.add_enabled_ui(!self.busy && self.session.is_some(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(self.t("Project Location…", "项目位置…"))
                    .clicked()
                {
                    self.open_site(Purpose::Location);
                }
                if ui
                    .button(self.t("Add Survey Point…", "添加测点…"))
                    .clicked()
                {
                    self.open_site(Purpose::Point);
                }
                if ui
                    .button(self.t("Add Geographic Path…", "添加地理路径…"))
                    .clicked()
                {
                    self.open_site(Purpose::Path);
                }
                self.trace_controls(ui);
            });
        });
        if self.site.snapshot.points > 0 || self.site.snapshot.paths > 0 {
            let show = self.t("Show survey points and paths", "显示测点与路径");
            ui.add_enabled(
                !self.tracing_path(),
                egui::Checkbox::new(&mut self.site.show, show),
            );
        }
        ui.separator();
    }

    pub(super) fn poll_site(&mut self, ctx: &Context) {
        for event in self.site.events.1.try_iter() {
            let result = match event {
                Event::Overlays(revision, result) => {
                    if self.site.overlay_revision.as_deref() == Some(&revision) {
                        match result {
                            Ok(mut overlays) => {
                                let ids = &self.site.snapshot.eraser_ids;
                                if ids.len() == overlays.paths.len() {
                                    for (path, id) in overlays.paths.iter_mut().zip(ids) {
                                        path.eraser_id.clone_from(id);
                                    }
                                }
                                self.site.overlays = Some(overlays);
                            }
                            Err(message) => {
                                self.site.overlays = None;
                                self.error = Some(message);
                            }
                        }
                    }
                    continue;
                }
                Event::Search(id, result) => (id, result.map(SiteReply::Places)),
                Event::Convert(id, result) => (id, result.map(SiteReply::Coordinates)),
                Event::Preview(id, result) => (
                    id,
                    result.map(|(info, pixels)| SiteReply::Map(info, pixels)),
                ),
            };
            if result.0 != self.site.generation {
                continue;
            }
            if let Some(draft) = self.site.draft.as_mut() {
                draft.waiting = false;
                match result.1 {
                    Ok(SiteReply::Places(places)) => draft.places = places,
                    Ok(SiteReply::Coordinates(value)) => draft.converted = Some(value),
                    Ok(SiteReply::Map(info, pixels))
                        if info.source == draft.source && info.zoom == draft.zoom =>
                    {
                        draft.converted = Some(info.coordinate.clone());
                        draft.map = Some(Map {
                            image: ctx.load_texture(
                                "site-map",
                                pixels,
                                egui::TextureOptions::LINEAR,
                            ),
                            info,
                        });
                    }
                    Ok(SiteReply::Map(_, _)) => {}
                    Err(error) => draft.error = Some(error),
                }
            }
        }
        if !self.is_native()
            && self.site.show
            && !self.busy
            && self.site.overlay_revision.as_deref() != self.modeling.revision()
            && let (Some(url), Some(revision)) =
                (self.session_url("site-overlays"), self.modeling.revision())
        {
            self.site.overlay_revision = Some(revision.into());
            self.site.trace.cancel_grab();
            self.site.overlays = None;
            let revision = revision.to_owned();
            let sender = self.site.events.0.clone();
            let ctx = ctx.clone();
            api::fetch(api::Request::get(url), move |result| {
                let _ = sender.send(Event::Overlays(revision, decode(result)));
                ctx.request_repaint();
            });
        }
    }

    pub(super) fn site_dialog(&mut self, ctx: &Context) {
        let Some(mut draft) = self.site.draft.take() else {
            return;
        };
        let mut fetch = None;
        let mut apply = false;
        let mut cancel = false;
        let modal = chrome::modal(ctx, "project-location", |ui| {
            let width = chrome::dialog_width(ctx, if self.is_native() { 460. } else { 910.0 });
            ui.set_width(width);
            let title = match draft.purpose {
                Purpose::Location => self.t("Project Location", "项目位置"),
                Purpose::Point => self.t("Survey Point", "测点"),
                Purpose::Path => self.t("Geographic Path", "地理路径"),
            };
            chrome::dialog_title(ui, title);
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 160.0).max(100.0))
                .show(ui, |ui| {
                    if self.is_native() {
                        self.site_fields(ui, &mut draft, &mut fetch);
                    } else {
                        ui.horizontal(|ui| {
                            let input = ui.add(
                                egui::TextEdit::singleline(&mut draft.query)
                                    .desired_width((ui.available_width() - 110.0).max(120.0))
                                    .hint_text(self.t("Search for a place", "搜索地点"))
                                    .char_limit(150),
                            );
                            if ui
                                .add_enabled(
                                    !draft.waiting && !draft.query.trim().is_empty(),
                                    egui::Button::new(self.t("Search", "搜索")),
                                )
                                .clicked()
                                || (!draft.waiting
                                    && input.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                            {
                                fetch = Some(("site-search", json!({"query":draft.query})));
                            }
                        });
                        let mut place = None;
                        if !draft.places.is_empty() {
                            egui::ScrollArea::vertical()
                                .id_salt("place-results")
                                .max_height(100.0)
                                .show(ui, |ui| {
                                    for row in &draft.places {
                                        if ui.button(&row.name).clicked() {
                                            place = Some([row.lat, row.lon]);
                                        }
                                    }
                                });
                        }
                        if let Some(position) = place {
                            draft.geographic(position);
                            draft.places.clear();
                            fetch = map_request(&draft);
                        }
                        if width >= 700.0 {
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(width * 0.54);
                                    self.site_map(ui, &mut draft, &mut fetch);
                                });
                                ui.vertical(|ui| self.site_fields(ui, &mut draft, &mut fetch));
                            });
                        } else {
                            self.site_map(ui, &mut draft, &mut fetch);
                            self.site_fields(ui, &mut draft, &mut fetch);
                        }
                    }
                    if draft.waiting {
                        ui.spinner();
                    }
                    if let Some(error) = &draft.error {
                        ui.label(RichText::new(error).color(chrome::colors(ui).error));
                    }
                });
            chrome::dialog_actions(ui, |ui| {
                let valid = if draft.purpose == Purpose::Path {
                    draft.nodes.len() >= if draft.closed { 3 } else { 2 }
                } else {
                    draft.position().is_some()
                };
                apply = ui
                    .add_enabled(
                        !self.busy && !draft.waiting && valid,
                        chrome::dialog_primary(self.t("Apply", "应用")),
                    )
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if self.is_native() && apply {
            // Applying the displayed origin unchanged must not create an
            // empty undo entry, including after viewing it in WGS 84.
            if draft.purpose == Purpose::Location
                && let Some(grid) = self.site.snapshot.datum
                && draft.position() == Some(json!({
                    "mode":"utm", "zone":grid.zone, "northern":grid.northern,
                    "values":[grid.origin[0], grid.origin[1]], "altitude":grid.origin[2]
                }))
            {
                return;
            }
            let valid = if draft.purpose == Purpose::Path {
                draft.nodes.iter().try_for_each(|p| {
                    self.site
                        .snapshot
                        .convert(p.clone(), false)
                        .and_then(|c| self.require_local(c))
                })
            } else {
                let locating = draft.purpose == Purpose::Location;
                self.site
                    .snapshot
                    .convert(draft.position().unwrap_or_default(), locating)
                    .and_then(|c| {
                        if locating {
                            Ok(())
                        } else {
                            self.require_local(c)
                        }
                    })
            };
            if let Err(e) = valid {
                draft.error = Some(e);
                self.site.draft = Some(draft);
                return;
            }
        }
        if apply {
            let request = match draft.purpose {
                Purpose::Location => {
                    json!({"op":"site_location", "position":draft.position(), "move_existing":draft.move_existing,
                    "capture":draft.bounds.map(|bounds| json!({"bounds":bounds, "source":draft.source, "zoom":draft.zoom}))})
                }
                Purpose::Point => {
                    json!({"op":"site_point", "position":draft.position(), "name":draft.name})
                }
                Purpose::Path => {
                    json!({"op":"site_path", "points":draft.nodes, "name":draft.name, "closed":draft.closed})
                }
            };
            if draft.purpose != Purpose::Location {
                self.site.show = true;
            }
            self.edit(ctx, request);
        } else if !cancel && !modal.should_close() {
            if let Some((endpoint, request)) = fetch {
                draft.error = None;
                if self.is_native() {
                    draft.converted = match self
                        .site
                        .snapshot
                        .convert(request, draft.purpose == Purpose::Location)
                    {
                        Ok(c) => Some(c),
                        Err(e) => {
                            draft.error = Some(e);
                            None
                        }
                    };
                } else {
                    draft.waiting = self.fetch_site(ctx, endpoint, request);
                }
            }
            self.site.draft = Some(draft);
        }
    }

    fn require_local(&self, point: Coordinates) -> Result<(), String> {
        if point.local.is_none() {
            return Err(self
                .t(
                    "Set the project location before adding geographic points.",
                    "请先设置项目位置，再添加地理坐标点。",
                )
                .into());
        }
        Ok(())
    }

    fn fetch_site(&mut self, ctx: &Context, endpoint: &'static str, request: Value) -> bool {
        let Some(url) = self.session_url(endpoint) else {
            return false;
        };
        self.site.generation += 1;
        let sequence = self.site.generation;
        let sender = self.site.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::json_request(url, request), move |result| {
            let message = match endpoint {
                "site-search" => Event::Search(sequence, decode(result)),
                "site-convert" => Event::Convert(sequence, decode(result)),
                _ => Event::Preview(
                    sequence,
                    decode::<MapImage>(result).and_then(|info| {
                        let bytes = STANDARD
                            .decode(&info.png)
                            .map_err(|error| error.to_string())?;
                        let pixels = super::components::png_thumbnail(bytes)?;
                        Ok((info, pixels))
                    }),
                ),
            };
            let _ = sender.send(message);
            ctx.request_repaint();
        });
        true
    }

    fn site_map(&self, ui: &mut Ui, draft: &mut Draft, fetch: &mut Option<(&'static str, Value)>) {
        let width = ui.available_width().min(512.0);
        let (rect, pointer) =
            ui.allocate_exact_size(Vec2::new(width, width * 0.625), Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, chrome::colors(ui).paper);
        if let Some(map) = &draft.map {
            painter.image(
                map.image.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            if let Some(position) = draft.latlon().map(|point| map.position(rect, point)) {
                painter.circle_filled(position, 5.0, Color32::WHITE);
                painter.circle_stroke(position, 5.0, Stroke::new(2.0_f32, chrome::colors(ui).marker));
            }
            let pins: Vec<_> = draft
                .node_pins
                .iter()
                .map(|&point| map.position(rect, point))
                .collect();
            for pair in pins.windows(2) {
                painter.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, chrome::colors(ui).marker));
            }
            if let Some([a, b]) = draft.bounds {
                let area = Rect::from_two_pos(map.position(rect, a), map.position(rect, b));
                painter.rect(
                    area,
                    0.0,
                    chrome::colors(ui).marker.gamma_multiply(0.12),
                    Stroke::new(1.0_f32, chrome::colors(ui).marker),
                    egui::StrokeKind::Inside,
                );
            }
            ui.label(RichText::new(&map.info.attribution).size(11.0).color(chrome::colors(ui).muted));
            if map.info.missing > 0 {
                ui.label(self.t("Some map tiles are unavailable.", "部分底图瓦片暂不可用。"));
            }
            if draft.capture_mode {
                if pointer.drag_started() {
                    draft.drag_start = ui
                        .input(|input| input.pointer.press_origin())
                        .map(|press| map.location(rect, press.clamp(rect.min, rect.max)));
                }
                if let (Some(start), Some(at)) = (draft.drag_start, pointer.interact_pointer_pos())
                    && (pointer.dragged() || pointer.drag_stopped() || pointer.drag_started())
                {
                    draft.bounds = Some([start, map.location(rect, at.clamp(rect.min, rect.max))]);
                }
                if pointer.drag_stopped() {
                    draft.drag_start = None;
                }
            } else if pointer.clicked()
                && let Some(at) = pointer.interact_pointer_pos()
            {
                let location = map.location(rect, at);
                draft.geographic(location);
                if let Some(point) = draft.position() {
                    if draft.purpose == Purpose::Path {
                        draft.nodes.push(point.clone());
                        draft.node_pins.push(location);
                    }
                    if !draft.waiting {
                        *fetch = Some(("site-convert", point));
                    }
                }
            }
        } else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                self.t(
                    "Load map imagery to pick a location",
                    "加载地图影像后可在图上取点",
                ),
                FontId::proportional(14.0),
                chrome::colors(ui).muted,
            );
        }
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, chrome::colors(ui).line),
            egui::StrokeKind::Inside,
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !draft.waiting,
                    egui::Button::new(self.t("Load Map", "加载地图")),
                )
                .clicked()
            {
                *fetch = map_request(draft);
            }
            let max = if draft.source == "s2cloudless" {
                17
            } else {
                19
            };
            ui.add_enabled(
                !draft.waiting,
                egui::DragValue::new(&mut draft.zoom)
                    .range(3..=max)
                    .prefix(self.t("Zoom ", "级别 ")),
            );
            let previous = draft.source.clone();
            chrome::combo_box("map-source")
                .selected_text(source_name(&draft.source))
                .show_ui(ui, |ui| {
                    for key in ["esri_imagery", "osm", "s2cloudless"] {
                        if chrome::combo_option(ui, &mut draft.source, key.into(), source_name(key))
                            .clicked()
                        {
                            ui.close();
                        }
                    }
                });
            if previous != draft.source {
                draft.map = None;
                if draft.source == "s2cloudless" {
                    draft.zoom = draft.zoom.min(17);
                }
            }
        });
    }

    fn site_fields(
        &self,
        ui: &mut Ui,
        draft: &mut Draft,
        fetch: &mut Option<(&'static str, Value)>,
    ) {
        ui.label(RichText::new(self.t("Location Point", "定位点")).strong());
        let previous = draft.mode;
        let before = draft.field_position();
        field_row(ui, self.t("Coordinates", "坐标系"), |ui| {
            let label = |mode| match mode {
                Mode::Wgs => "WGS 84",
                Mode::Utm => "UTM",
                Mode::Local => self.t("Local metres", "本地米制"),
            };
            chrome::combo_box("site-coordinate-mode")
                .selected_text(label(draft.mode))
                .show_ui(ui, |ui| {
                    for mode in [Mode::Wgs, Mode::Utm, Mode::Local] {
                        if mode == Mode::Local
                            && self.is_native()
                            && draft.purpose == Purpose::Location
                        {
                            continue;
                        }
                        if chrome::combo_option(ui, &mut draft.mode, mode, label(mode)).clicked() {
                            ui.close();
                        }
                    }
                });
        });
        if previous != draft.mode {
            if self.is_native() {
                let source = draft.original_position.take().or_else(|| before.clone());
                draft.converted = source.clone().and_then(|v| {
                    self.site
                        .snapshot
                        .convert(v, draft.purpose == Purpose::Location)
                        .ok()
                });
                draft.original_position = source;
                draft.error = None;
            }
            let converted = draft.converted.clone().unwrap_or_default();
            if self.is_native() && draft.mode != Mode::Local {
                draft.values[2] = converted
                    .altitude
                    .map(|v| v.to_string())
                    .unwrap_or_default();
            }
            // A later edit to just one field must not round the other axes.
            let coordinate = |v: f64, digits: usize| {
                if self.is_native() { v.to_string() } else { format!("{v:.digits$}") }
            };
            match draft.mode {
                Mode::Wgs => {
                    draft.values[0] = converted.lat.map(|v| coordinate(v, 8)).unwrap_or_default();
                    draft.values[1] = converted.lon.map(|v| coordinate(v, 8)).unwrap_or_default();
                }
                Mode::Utm => {
                    draft.values[0] = converted
                        .easting
                        .map(|v| coordinate(v, 3))
                        .unwrap_or_default();
                    draft.values[1] = converted
                        .northing
                        .map(|v| coordinate(v, 3))
                        .unwrap_or_default();
                    if let Some(zone) = converted.zone {
                        draft.zone = zone;
                    }
                    if let Some(northern) = converted.northern {
                        draft.northern = northern;
                    }
                }
                Mode::Local => {
                    draft.values = match converted.local {
                        Some(point) => point.map(|value| coordinate(value, 3)),
                        None if self.is_native() => Default::default(),
                        None => ["0.000".into(), "0.000".into(), "0.000".into()],
                    }
                }
            }
            if draft.field_position().is_none() {
                draft.original_position = None;
            }
        }
        let labels = match draft.mode {
            Mode::Wgs => [
                self.t("Latitude", "纬度"),
                self.t("Longitude", "经度"),
                self.t("Altitude (m)", "高程 (m)"),
            ],
            Mode::Utm => [
                self.t("Easting (m)", "东坐标 (m)"),
                self.t("Northing (m)", "北坐标 (m)"),
                self.t("Altitude (m)", "高程 (m)"),
            ],
            Mode::Local => ["X (m)", "Y (m)", "Z (m)"],
        };
        for (index, label) in labels.into_iter().enumerate() {
            if !self.is_native()
                && index == 2
                && draft.purpose == Purpose::Location
                && draft.mode != Mode::Local
            {
                continue;
            }
            field_row(ui, label, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut draft.values[index])
                        .desired_width(ui.available_width())
                        .char_limit(22),
                );
            });
        }
        if draft.mode == Mode::Utm {
            field_row(ui, self.t("UTM zone", "UTM 分区"), |ui| {
                ui.add(egui::DragValue::new(&mut draft.zone).range(1..=60));
                ui.selectable_value(&mut draft.northern, true, "N");
                ui.selectable_value(&mut draft.northern, false, "S");
            });
        }
        if self.is_native() && previous == draft.mode && before != draft.field_position() {
            draft.original_position = None;
            draft.converted = None;
            draft.error = None;
        }
        if let Some(position) = draft.position() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!draft.waiting, egui::Button::new(self.t("Convert", "转换")))
                    .clicked()
                {
                    *fetch = Some(("site-convert", position.clone()));
                }
                if draft.purpose == Purpose::Path
                    && ui.button(self.t("Add Path Point", "添加路径点")).clicked()
                {
                    draft.nodes.push(position);
                    if let Some(location) = draft.latlon() {
                        draft.node_pins.push(location);
                    } else {
                        draft.node_pins.clear();
                    }
                }
            });
        }
        if let Some(converted) = &draft.converted {
            if self.is_native()
                && let Some([x, y, z]) = converted.local
            {
                ui.small(format!("XYZ  {x:.3}, {y:.3}, {z:.3} m"));
            }
            if let (Some(lat), Some(lon)) = (converted.lat, converted.lon) {
                ui.small(format!("WGS 84  {lat:.6}°, {lon:.6}°"));
            }
            if let (Some(zone), Some(east), Some(north)) =
                (converted.zone, converted.easting, converted.northing)
            {
                ui.small(format!(
                    "UTM {zone}{}  {east:.2}, {north:.2} m",
                    if converted.northern == Some(true) {
                        "N"
                    } else {
                        "S"
                    }
                ));
            }
        }
        if draft.purpose == Purpose::Location {
            ui.separator();
            if !self.is_native() {
                ui.label(RichText::new(self.t("Map Capture", "底图范围")).strong());
                ui.checkbox(
                    &mut draft.capture_mode,
                    self.t("Draw a rectangle on the map", "在地图上框选范围"),
                );
                if draft.bounds.is_some()
                    && ui
                        .small_button(self.t("Clear Rectangle", "清除范围"))
                        .clicked()
                {
                    draft.bounds = None;
                }
            }
            if self.site.snapshot.origin.is_some() {
                ui.checkbox(
                    &mut draft.move_existing,
                    self.t("Allow moving the existing origin", "允许移动现有定位点"),
                );
            }
        } else {
            field_row(ui, self.t("Name", "名称"), |ui| {
                ui.add(egui::TextEdit::singleline(&mut draft.name).char_limit(120));
            });
            if draft.purpose == Purpose::Path {
                ui.label(format!(
                    "{} {}",
                    draft.nodes.len(),
                    self.t("path points", "个路径点")
                ));
                ui.checkbox(&mut draft.closed, self.t("Close boundary", "闭合边界"));
                if ui
                    .add_enabled(
                        !draft.nodes.is_empty(),
                        egui::Button::new(self.t("Remove Last Point", "移除末点")),
                    )
                    .clicked()
                {
                    let count = draft.nodes.len();
                    draft.nodes.pop();
                    if draft.node_pins.len() == count {
                        draft.node_pins.pop();
                    } else {
                        draft.node_pins.clear();
                    }
                }
            }
        }
    }

    pub(super) fn draw_site(&self, ui: &Ui, pointer: Option<egui::Pos2>) -> bool {
        if self.site.show
            && let Some(overlays) = &self.site.overlays
        {
            let points = overlays.points.iter().map(|point| {
                (
                    std::slice::from_ref(&point.position),
                    false,
                    point.name.as_str(),
                    None,
                )
            });
            let paths = overlays
                .paths
                .iter()
                .enumerate()
                .filter_map(|(index, path)| {
                    (!self.site.trace.moving(index)).then_some((
                        path.points.as_slice(),
                        path.closed,
                        path.name.as_str(),
                        path.eraser_id.as_deref(),
                    ))
                });
            let hit = self.viewport.draw_site_marks(ui.painter(), points.chain(paths), pointer, None);
            if self.tracing_path() {
                self.draw_trace(ui, overlays);
            }
            return hit;
        }
        false
    }
}

enum SiteReply {
    Places(Vec<Place>),
    Coordinates(Coordinates),
    Map(MapImage, egui::ColorImage),
}

fn map_request(draft: &Draft) -> Option<(&'static str, Value)> {
    Some((
        "site-preview",
        json!({"position":draft.position()?, "zoom":draft.zoom, "source":draft.source}),
    ))
}

fn decode<T: serde::de::DeserializeOwned>(result: Result<Vec<u8>, String>) -> Result<T, String> {
    result.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|error| error.to_string()))
}

fn source_name(key: &str) -> &'static str {
    match key {
        "osm" => "OpenStreetMap",
        "s2cloudless" => "Sentinel-2",
        _ => "Esri World Imagery",
    }
}
