use std::collections::HashMap;

#[cfg(any(debug_assertions, feature = "qa-benchmark"))]
#[path = "view_benchmark.rs"]
mod benchmark;

use eframe::egui::{self, Align, Layout, Pos2, Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2};
use eframe::egui_wgpu::RenderState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    Action, Tool, Workbench,
    appearance::{AppearanceSnapshot, FaceMode, PaneAppearance},
};
use crate::{
    chrome,
    viewport::{
        CaptureSource, CubeFace, HomeCamera, SelectionOutline, View, Viewport, ViewportCursor,
        ViewportResponse, ViewportTool,
    },
};

pub(crate) const MAIN: usize = 1;
const GUTTER: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ViewLayout {
    #[default]
    Single,
    Two,
    TwoStacked,
    TwoWide,
    Four,
    Three,
    ThreeMirror,
}

impl ViewLayout {
    const ALL: [Self; 7] = [
        Self::Single,
        Self::Two,
        Self::TwoStacked,
        Self::TwoWide,
        Self::Four,
        Self::Three,
        Self::ThreeMirror,
    ];

    fn columns(self) -> &'static [&'static [usize]] {
        match self {
            Self::Single => &[&[MAIN]],
            Self::Two | Self::TwoWide => &[&[MAIN], &[0]],
            Self::TwoStacked => &[&[MAIN, 3]],
            Self::Four => &[&[0, 2], &[MAIN, 3]],
            Self::Three => &[&[MAIN], &[0, 2]],
            Self::ThreeMirror => &[&[0, 2], &[MAIN]],
        }
    }

    fn supported(self) -> bool {
        !cfg!(target_arch = "wasm32") || matches!(self, Self::Single | Self::Two | Self::TwoStacked)
    }

    fn label(self, app: &Workbench) -> &str {
        match self {
            Self::Single => app.t("Single", "单视图"),
            Self::Two => app.t("Side by side", "左右双视"),
            Self::TwoStacked => app.t("Stacked", "上下双视"),
            Self::TwoWide => app.t("Wide left", "左宽双视"),
            Self::Four => app.t("Four views", "四视图"),
            Self::Three => app.t("Three left", "左大三视"),
            Self::ThreeMirror => app.t("Three right", "右大三视"),
        }
    }

    fn defaults(self) -> Lines {
        Lines {
            columns: if self == Self::TwoWide {
                2.0 / 3.0
            } else {
                0.5
            },
            rows: [0.5; 2],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct Lines {
    columns: f32,
    rows: [f32; 2],
}

impl Lines {
    fn valid(self) -> bool {
        [self.columns, self.rows[0], self.rows[1]]
            .into_iter()
            .all(|ratio| ratio > 0. && ratio < 1.)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
struct PaneHome {
    camera: HomeCamera,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<formo_api::SceneStyle>,
    #[serde(default)]
    locked: bool,
    // Remember a live overview across project switches. IGZ stores exact poses.
    #[serde(skip)]
    follows_canvas: bool,
}

#[derive(Deserialize, Serialize)]
struct ViewHome {
    layout: ViewLayout,
    #[serde(flatten)]
    lines: Lines,
    #[serde(default)]
    panes: [Option<PaneHome>; 4],
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct ProjectViews {
    home: ViewHome,
    active: usize,
    expanded: bool,
    preserve_original: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    Columns,
    Rows(usize),
    Cross,
}

struct Divider {
    axis: Axis,
    rect: Rect,
}

#[derive(Clone, Copy)]
struct SplitDrag {
    axis: Axis,
    start: Pos2,
    original: Lines,
}

type PaneRects = [Option<Rect>; 4];

fn pixel_split(rect: Rect, horizontal: bool, share: f32) -> (Rect, Rect, Rect) {
    let (min, max) = if horizontal {
        (rect.left(), rect.right())
    } else {
        (rect.top(), rect.bottom())
    };
    let available = (max - min - GUTTER).max(1.0);
    let clamp = (66.0 / available).min(0.5);
    let edge = (min + available * share.clamp(clamp, 1.0 - clamp)).round();
    let mut first = rect;
    let mut second = rect;
    if horizontal {
        first.max.x = edge;
        second.min.x = edge + GUTTER;
    } else {
        first.max.y = edge;
        second.min.y = edge + GUTTER;
    }
    let gap = Rect::from_min_max(
        if horizontal {
            first.right_top()
        } else {
            first.left_bottom()
        },
        if horizontal {
            second.left_bottom()
        } else {
            second.right_top()
        },
    );
    (first, second, gap)
}

fn arrange(
    layout: ViewLayout,
    lines: Lines,
    expanded: Option<usize>,
    rect: Rect,
) -> (PaneRects, Vec<Divider>) {
    let mut panes = [None; 4];
    let mut bars = Vec::with_capacity(4);
    if let Some(slot) = expanded {
        panes[slot] = Some(rect);
        return (panes, bars);
    }
    let columns = layout.columns();
    let areas = if columns.len() == 2 {
        let (left, right, gap) = pixel_split(rect, true, lines.columns);
        bars.push(Divider {
            axis: Axis::Columns,
            rect: gap,
        });
        [left, right]
    } else {
        [rect, Rect::NOTHING]
    };
    for (column, slots) in columns.iter().enumerate() {
        if slots.len() == 2 {
            let (top, bottom, gap) = pixel_split(areas[column], false, lines.rows[column]);
            panes[slots[0]] = Some(top);
            panes[slots[1]] = Some(bottom);
            bars.push(Divider {
                axis: Axis::Rows(column),
                rect: gap,
            });
        } else {
            panes[slots[0]] = Some(areas[column]);
        }
    }
    if layout == ViewLayout::Four && (lines.rows[0] - lines.rows[1]).abs() < 0.004 {
        let center = Pos2::new(bars[0].rect.center().x, bars[1].rect.center().y);
        bars.push(Divider {
            axis: Axis::Cross,
            rect: Rect::from_center_size(center, Vec2::splat(13.0)),
        });
    }
    (panes, bars)
}

#[derive(Clone, Copy)]
struct PanePress {
    slot: usize,
    button: egui::PointerButton,
    activated: bool,
}

pub(super) struct ViewGrid {
    layout: ViewLayout,
    lines: Lines,
    expanded: Option<usize>,
    dragging: Option<SplitDrag>,
    pointer: Option<PanePress>,
    notice_press: Option<egui::PointerButton>,
    hidden: [Option<Viewport>; 4],
    scenes: [Option<String>; 4],
    initialized: [bool; 4],
    gpu_panes: Option<[bool; 4]>,
    preserve_original: bool,
    document_appearance: AppearanceSnapshot,
    appearances: HashMap<usize, PaneAppearance>,
    #[cfg(not(target_arch = "wasm32"))]
    marks: [formo_api::WatermarkBundle; 4],
    #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
    benchmark: Option<benchmark::Benchmark>,
}

impl Default for ViewGrid {
    fn default() -> Self {
        Self {
            layout: ViewLayout::Single,
            lines: ViewLayout::Single.defaults(),
            expanded: None,
            dragging: None,
            pointer: None,
            notice_press: None,
            hidden: std::array::from_fn(|_| None),
            scenes: std::array::from_fn(|_| None),
            initialized: [false, true, false, false],
            gpu_panes: None,
            preserve_original: false,
            document_appearance: AppearanceSnapshot::default(),
            appearances: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            marks: Default::default(),
            #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
            benchmark: None,
        }
    }
}

impl Workbench {
    pub(super) fn lookup_pane(&self, slot: usize) -> Option<&Viewport> {
        if slot == self.viewport.slot() {
            Some(&self.viewport)
        } else {
            self.view_grid.hidden[slot].as_ref()
        }
    }

    pub(super) fn extra_pane(&self) -> Option<usize> {
        let slot = self.viewport.slot();
        (slot != MAIN).then_some(slot)
    }

    fn view_home(&self) -> ViewHome {
        ViewHome {
            layout: self.view_grid.layout,
            lines: self
                .view_grid
                .dragging
                .map_or(self.view_grid.lines, |drag| drag.original),
            panes: std::array::from_fn(|slot| {
                self.lookup_pane(slot).map(|pane| PaneHome {
                    camera: pane.camera_pose(),
                    style: self
                        .is_native()
                        .then(|| {
                            self.view_grid
                                .appearances
                                .get(&slot)
                                .map(|a| a.document.style)
                        })
                        .flatten(),
                    locked: pane.locked,
                    follows_canvas: pane.follows_canvas(),
                })
            }),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn capture_native_view(&self) -> crate::native::Capture {
        let home = self.view_home();
        crate::native::Capture {
            camera: home.panes[MAIN].expect("primary viewport").camera,
            layout: (!self.view_grid.preserve_original).then(|| serde_json::json!(home)),
        }
    }

    pub(super) fn view_save_parameters(&self) -> String {
        let home = self.view_home();
        let camera =
            serde_json::to_string(&home.panes[MAIN].unwrap().camera).expect("finite camera");
        let mut parameters = format!("camera={}", urlencoding::encode(&camera));
        if !self.view_grid.preserve_original {
            let serialized =
                if home.layout == ViewLayout::Single && !home.panes[MAIN].unwrap().locked {
                    "null".to_owned()
                } else {
                    serde_json::to_string(&home).expect("finite view layout and cameras")
                };
            parameters.push_str("&views=");
            parameters.push_str(&urlencoding::encode(&serialized));
        }
        parameters
    }

    pub(super) fn read_view_home(&mut self, raw: Value) {
        let Some(layout) = raw.get("layout").cloned() else {
            return;
        };
        if let Ok(layout) = serde_json::from_value::<ViewLayout>(layout) {
            if !layout.supported() {
                self.view_grid.preserve_original = true;
                return;
            }
            let mut home = ViewHome {
                layout,
                lines: layout.defaults(),
                panes: [None; 4],
            };
            if let Ok(lines) = serde_json::from_value::<Lines>(raw.clone())
                && lines.valid()
            {
                home.lines = lines;
            }
            if let Some(panes) = raw.get("panes").and_then(Value::as_array) {
                for (slot, pane) in panes.iter().take(4).enumerate() {
                    home.panes[slot] = serde_json::from_value(pane.clone()).ok();
                }
            }
            // Native FM resolves both possible sources of the primary
            // camera before opening. Avoid a second f32 angle round trip.
            if !self.is_native() && let Some(main) = &mut home.panes[MAIN] {
                main.camera = self.viewport.camera_pose();
            }
            self.install_view_home(home);
        } else {
            self.view_grid.preserve_original = true;
        }
    }

    fn install_view_home(&mut self, mut home: ViewHome) {
        self.set_view_layout(home.layout, false);
        self.view_grid.lines = home.lines;
        for (slot, pane) in home.panes.iter_mut().enumerate() {
            if let Some(state) = pane.take() {
                self.make_pane(slot, home.layout);
                let view = if slot == self.viewport.slot() {
                    &mut self.viewport
                } else {
                    self.view_grid.hidden[slot].as_mut().unwrap()
                };
                view.apply_pose(&state.camera);
                if state.follows_canvas {
                    view.fit_opening_view();
                }
                view.locked = state.locked;
                if self.is_native() {
                    self.set_native_style(slot, state.style.unwrap_or_default());
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn project_views(&self) -> ProjectViews {
        ProjectViews {
            home: self.view_home(),
            active: self.viewport.slot(),
            expanded: self.view_expanded(),
            preserve_original: self.view_grid.preserve_original,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn restore_project_views(&mut self, views: ProjectViews) {
        self.install_view_home(views.home);
        self.activate_pane(views.active);
        self.view_grid.expanded = views.expanded.then_some(views.active);
        self.view_grid.preserve_original = views.preserve_original;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn refresh_shadow_site(&mut self) {
        for slot in 0..4 {
            if let Some(state) = self.view_grid.appearances.get(&slot)
                && state.document.style.shadow.enabled
            {
                self.set_native_style(slot, state.document.style);
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn native_marks(&self) -> &formo_api::WatermarkBundle {
        &self.view_grid.marks[self.viewport.slot()]
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn load_native_watermarks(
        &mut self,
        panes: Option<Box<[formo_api::WatermarkBundle; 4]>>,
    ) {
        if panes.is_none() && self.view_grid.marks.iter().all(|p| p.stack.is_default()) {
            return;
        }
        for (slot, marks) in panes
            .map(|v| *v)
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            if self.view_grid.marks[slot] != marks {
                self.view_grid.marks[slot] = marks;
                let style = self
                    .view_grid
                    .appearances
                    .get(&slot)
                    .map(|p| p.document.style)
                    .unwrap_or_default();
                self.set_native_style(slot, style);
            }
        }
    }

    pub(super) fn set_native_style(&mut self, slot: usize, style: formo_api::SceneStyle) {
        #[cfg(not(target_arch = "wasm32"))]
        let empty = self.view_grid.marks[slot].stack.is_default();
        #[cfg(target_arch = "wasm32")]
        let empty = true;
        if empty && style == formo_api::SceneStyle::default() {
            self.view_grid.appearances.remove(&slot);
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            self.view_grid.appearances.insert(
                slot,
                PaneAppearance::from_style(
                    style,
                    self.site.latlon(),
                    self.north.degrees,
                    super::appearance::shadow_year(),
                )
                .with_native_marks(&self.view_grid.marks[slot]),
            );
        }
        let state = self.view_grid.appearances.get(&slot);
        if slot == self.viewport.slot() {
            self.viewport.set_pane_appearance(state);
            self.follow_pane_appearance(state.map(|a| a.document.clone()).unwrap_or_default());
        } else if let Some(Some(pane)) = self.view_grid.hidden.get_mut(slot) {
            pane.set_pane_appearance(state);
        }
    }

    pub(super) fn refresh_scene_focus(&mut self, focus: HashMap<usize, String>, recall: bool) {
        // An ordinary model refresh carries no scene selection. Keep each
        // pane on its last named view unless the view was removed.
        let exists = |id: &String| self.views.iter().any(|v| &v.id == id);
        for saved in &mut self.view_grid.scenes {
            if saved.as_ref().is_some_and(|id| !exists(id)) {
                *saved = None;
            }
        }
        self.current_view = self.current_view.take().filter(exists);
        for (slot, id) in focus {
            let Some(view) = self.views.iter().find(|v| v.id == id) else {
                continue;
            };
            let (pane, current) = if slot == self.viewport.slot() {
                (&mut self.viewport, &mut self.current_view)
            } else if let Some(Some(pane)) = self.view_grid.hidden.get_mut(slot) {
                (pane, &mut self.view_grid.scenes[slot])
            } else {
                continue;
            };
            if recall {
                if pane.locked {
                    continue;
                }
                if let Some(camera) = &view.camera {
                    pane.apply_pose(camera);
                }
            }
            *current = Some(id);
            if recall && let Some(style) = view.style {
                self.set_native_style(slot, style);
            }
        }
    }

    pub(super) fn load_view_scenes(
        &mut self,
        main: Option<String>,
        mut views: HashMap<usize, String>,
    ) {
        self.view_grid.scenes = std::array::from_fn(|slot| views.remove(&slot));
        self.view_grid.scenes[MAIN] = main;
        self.current_view = self.view_grid.scenes[self.viewport.slot()].take();
    }

    pub(super) fn load_view_appearance(
        &mut self,
        document: AppearanceSnapshot,
        panes: HashMap<usize, PaneAppearance>,
        replaced: bool,
    ) {
        self.view_grid.document_appearance = document;
        self.view_grid.appearances = panes;
        self.viewport
            .set_pane_appearance(self.view_grid.appearances.get(&self.viewport.slot()));
        for pane in self.view_grid.hidden.iter_mut().flatten() {
            pane.set_pane_appearance(self.view_grid.appearances.get(&pane.slot()));
        }
        self.load_appearance(
            self.view_grid
                .appearances
                .get(&self.viewport.slot())
                .map_or(&self.view_grid.document_appearance, |state| &state.document)
                .clone(),
            replaced,
        );
    }

    fn swap_pane(&mut self, slot: usize) {
        let original = self.viewport.slot();
        if original == slot {
            return;
        }
        let next = self.view_grid.hidden[slot].take().expect("existing pane");
        self.view_grid.hidden[original] = Some(std::mem::replace(&mut self.viewport, next));
    }

    fn activate_pane(&mut self, slot: usize) {
        let original = self.viewport.slot();
        if original != slot {
            #[cfg(not(target_arch = "wasm32"))]
            if self.tracing_path() { self.set_tool(Tool::Select); }
            self.cancel_lens_input();
            self.stop_scene_transition();
            self.view_grid.scenes[original] = self.current_view.take();
            let lock = self.viewport.axis_lock;
            self.swap_pane(slot);
            self.viewport
                .exchange_capture(self.view_grid.hidden[original].as_mut().unwrap());
            self.viewport.axis_lock = lock;
            self.current_view = self.view_grid.scenes[slot].take();
            self.follow_pane_appearance(
                self.view_grid
                    .appearances
                    .get(&slot)
                    .map_or(&self.view_grid.document_appearance, |state| &state.document)
                    .clone(),
            );
            self.group_click = None;
        }
    }

    pub(super) fn reset_view_grid(&mut self, render: Option<&RenderState>) {
        self.activate_pane(MAIN);
        self.view_grid = ViewGrid::default();
        self.viewport.locked = false;
        self.viewport.clear_capture_scene();
        self.sync_gpu_panes(render, [false; 4]);
    }

    pub(super) fn sync_gpu_panes(&mut self, render: Option<&RenderState>, visible: [bool; 4]) {
        if self.view_grid.gpu_panes != Some(visible)
            && let Some(render) = render
        {
            Viewport::retain_gpu_panes(render, visible);
            self.view_grid.gpu_panes = Some(visible);
        }
    }

    pub(super) fn sync_single_gpu_pane(&mut self, render: Option<&RenderState>, shows_model: bool) {
        let mut visible = [false; 4];
        visible[self.viewport.slot()] = shows_model;
        self.sync_gpu_panes(render, visible);
    }

    fn make_pane(&mut self, slot: usize, layout: ViewLayout) {
        if self.view_grid.initialized[slot] {
            return;
        }
        let mut pane = Viewport::empty(slot);
        pane.sync_geometry(&self.viewport);
        pane.set_pane_appearance(self.view_grid.appearances.get(&slot));
        pane.fit();
        let side = match slot {
            0 => CubeFace::Top,
            2 => CubeFace::Front,
            _ if layout == ViewLayout::TwoStacked => CubeFace::Top,
            _ => CubeFace::Right,
        };
        pane.set_view(View::Standard(side));
        pane.fit();
        self.view_grid.hidden[slot] = Some(pane);
        self.view_grid.initialized[slot] = true;
    }

    fn set_view_layout(&mut self, layout: ViewLayout, refit: bool) {
        if !layout.supported() || self.view_grid.layout == layout {
            return;
        }
        self.stop_scene_transition();
        if refit
            && self.view_grid.hidden.iter().all(Option::is_none)
            && !self.viewport.locked
            && self.viewport.follows_canvas()
        {
            self.viewport.fit();
        }
        let new_panes = layout
            .columns()
            .iter()
            .flat_map(|column| column.iter().copied());
        for index in new_panes.clone() {
            self.make_pane(index, layout);
        }
        let previous = self.view_grid.layout;
        if (previous == ViewLayout::TwoStacked) != (layout == ViewLayout::TwoStacked) {
            let (before, after) = if layout == ViewLayout::TwoStacked {
                (CubeFace::Right, CubeFace::Top)
            } else {
                (CubeFace::Top, CubeFace::Right)
            };
            let pane = if self.viewport.slot() == 3 {
                Some(&mut self.viewport)
            } else {
                self.view_grid.hidden[3].as_mut()
            };
            if let Some(pane) = pane
                && !pane.locked
                && pane.standard_view() == Some(before)
            {
                pane.set_view(View::Standard(after));
            }
        }
        if !new_panes.clone().any(|slot| slot == self.viewport.slot()) {
            self.activate_pane(MAIN);
        }
        self.viewport.cancel_navigation();
        self.view_grid.pointer = None;
        self.view_grid.dragging = None;
        self.view_grid.expanded = None;
        self.view_grid.layout = layout;
        self.view_grid.lines = layout.defaults();
    }

    pub(super) fn sync_view_geometry(&mut self, keep_frame: bool) {
        for pane in self.view_grid.hidden.iter_mut().flatten() {
            if keep_frame {
                pane.pin_current_frame();
            }
            pane.sync_geometry(&self.viewport);
        }
    }

    // Explicit frame commands share a target. Gestures and automatic
    // layout adjustments stay local to the originating viewport.
    pub(super) fn fit_visible_views(&mut self, fit: impl Fn(&mut Viewport)) {
        fit(&mut self.viewport);
        if !self.is_native() || self.view_expanded() {
            return;
        }
        for &slot in self.view_grid.layout.columns().iter().copied().flatten() {
            // Non-active panes live in hidden, even when they are visible.
            if let Some(pane) = self.view_grid.hidden[slot].as_mut()
                && !pane.locked
                && pane.shows_model()
            {
                fit(pane);
            }
        }
    }

    pub(super) fn has_multiple_views(&self) -> bool {
        self.view_grid.layout != ViewLayout::Single
    }

    pub(super) fn cancel_divider_drag(&mut self) -> bool {
        if let Some(drag) = self.view_grid.dragging.take() {
            self.view_grid.lines = drag.original;
            return true;
        }
        false
    }

    pub(super) fn expand_active_view(&mut self) {
        self.cancel_divider_drag();
        self.viewport.cancel_navigation();
        self.view_grid.pointer = None;
        self.view_grid.expanded = if self.view_grid.expanded.is_some() {
            None
        } else {
            Some(self.viewport.slot())
        };
    }

    pub(super) fn view_expanded(&self) -> bool {
        self.view_grid.expanded.is_some()
    }

    pub(super) fn view_layout_button(&mut self, ui: &mut Ui, width: f32) {
        let layout = self.view_grid.layout;
        let response = self.command_dropdown(ui, "four_views", self.t("View layout", "视口布局"),
            width, self.session.is_some() && !self.busy);
        chrome::menu(&response).show(|ui| {
            ui.label(
                RichText::new(self.t("View layout", "视口布局"))
                    .size(17.0)
                    .strong(),
            );
            ui.add_space(7.0);
            egui::Grid::new("view_layouts")
                .spacing(Vec2::new(8.0, 4.0))
                .show(ui, |ui| {
                    for row in 0..4 {
                        for index in [row, row + 4] {
                            let Some(choice) = ViewLayout::ALL
                                .get(index)
                                .copied()
                                .filter(|choice| choice.supported())
                            else {
                                continue;
                            };
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(131.0, 38.0), Sense::click());
                            let title = choice.label(self);
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::SelectableLabel,
                                    true,
                                    layout == choice,
                                    title,
                                )
                            });
                            if layout == choice {
                                chrome::accent(ui.painter(), rect);
                            } else if response.hovered() {
                                ui.painter().rect_filled(rect, 0.0, chrome::colors(ui).line);
                            }
                            layout_icon(ui, Pos2::new(rect.left() + 22.0, rect.center().y), choice);
                            ui.painter().text(
                                Pos2::new(rect.left() + 46.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                title,
                                egui::FontId::proportional(14.0),
                                chrome::colors(ui).ink,
                            );
                            if response.clicked() {
                                if layout != choice {
                                    self.set_view_layout(choice, true);
                                    self.view_grid.preserve_original = false;
                                    self.mark_document_changed();
                                }
                                ui.close();
                            }
                        }
                        ui.end_row();
                    }
                });
            ui.separator();
            if ui
                .add_enabled(
                    self.enabled(Action::ExpandView, ui.ctx()),
                    egui::Button::new(Action::ExpandView.label(self)),
                )
                .on_hover_text(self.shortcuts.label(Action::ExpandView, ui.ctx()))
                .clicked()
            {
                self.run(ui.ctx(), Action::ExpandView);
                ui.close();
            }
        });
    }

    fn show_dividers(&mut self, ui: &mut Ui, bounds: Rect, bars: Vec<Divider>, focused: bool) {
        let (press, position, released) = ui.input(|input| {
            let event_position = |pressed| {
                input.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: down,
                        ..
                    } if *down == pressed => Some(*pos),
                    _ => None,
                })
            };
            (
                event_position(true),
                event_position(false).or(input.pointer.latest_pos()),
                !input.pointer.primary_down(),
            )
        });
        let can_start = self.view_grid.pointer.is_none()
            && !self.busy
            && !self.document_modal()
            && !self.delivery.modal()
            && self.confirm.is_none()
            && !self.tools_open
            && self.dialog.is_none()
            && !egui::Popup::is_any_open(ui.ctx());
        let mut start = None;
        for Divider { axis, rect } in bars.into_iter().rev() {
            let response = ui.interact(
                rect,
                ui.id().with(("view_divider", axis_id(axis))),
                Sense::drag(),
            );
            let cursor = match axis {
                Axis::Columns => egui::CursorIcon::ResizeHorizontal,
                Axis::Rows(_) => egui::CursorIcon::ResizeVertical,
                Axis::Cross => egui::CursorIcon::Move,
            };
            if self.view_grid.pointer.is_none() && (response.hovered() || response.dragged()) {
                ui.ctx().set_cursor_icon(cursor);
            }
            let moving = self
                .view_grid
                .dragging
                .is_some_and(|drag| drag.axis == axis);
            if !matches!(axis, Axis::Cross) || response.hovered() || moving {
                ui.painter().rect_filled(
                    rect,
                    0.,
                    if moving || response.hovered() {
                        chrome::colors(ui).muted
                    } else {
                        chrome::colors(ui).line
                    },
                );
            }
            if can_start
                && start.is_none()
                && let Some(origin) = press.filter(|origin| rect.contains(*origin))
                && ui.ctx().layer_id_at(origin) == Some(ui.layer_id())
            {
                start = Some(SplitDrag {
                    axis,
                    start: origin,
                    original: self.view_grid.lines,
                });
            }
        }
        if self.view_grid.dragging.is_none() {
            self.view_grid.dragging = start;
        }
        if let Some(drag) = self.view_grid.dragging {
            if !focused || position.is_none() {
                self.cancel_divider_drag();
                return;
            }
            let delta = position.unwrap() - drag.start;
            let mut lines = drag.original;
            let moved = |original: f32, delta: f32, total: f32| {
                let length = (total - GUTTER).max(1.0);
                let min = (66.0 / length).min(0.5);
                (original + delta / length).clamp(min, 1.0 - min)
            };
            if matches!(drag.axis, Axis::Columns | Axis::Cross) {
                lines.columns = moved(lines.columns, delta.x, bounds.width());
            }
            match drag.axis {
                Axis::Rows(index) => {
                    lines.rows[index] = moved(lines.rows[index], delta.y, bounds.height())
                }
                Axis::Cross => {
                    lines.rows = lines
                        .rows
                        .map(|ratio| moved(ratio, delta.y, bounds.height()))
                }
                _ => {}
            }
            if self.view_grid.lines != lines {
                self.view_grid.lines = lines;
                ui.ctx().request_repaint();
            }
            if released {
                self.view_grid.dragging = None;
                if lines != drag.original {
                    self.mark_document_changed();
                }
            }
        }
    }

    pub(super) fn uninterrupted_input(&self, input: &egui::InputState) -> bool {
        // A cursor may leave and return between repaints. Only an
        // interruption between press and release breaks capture. A
        // leave before a new press must not swallow the first click.
        let mut held = self.view_grid.pointer.map(|p| p.button)
            .or_else(|| self.view_grid.dragging.map(|_| egui::PointerButton::Primary));
        let interrupted = input.events.iter().any(|event| match event {
            egui::Event::WindowFocused(false) => true,
            egui::Event::PointerGone => held.is_some(),
            egui::Event::PointerButton { button, pressed, .. } => {
                if *pressed && matches!(button, egui::PointerButton::Primary
                    | egui::PointerButton::Secondary | egui::PointerButton::Middle)
                {
                    held.get_or_insert(*button);
                } else if !*pressed && held == Some(*button) {
                    held = None;
                }
                false
            }
            _ => false,
        });
        input.focused && !interrupted && (held.is_none() || input.pointer.hover_pos().is_some())
    }

    pub(super) fn model_panes(
        &mut self,
        ui: &mut Ui,
        playback: Option<&CaptureSource>,
        render: Option<&RenderState>,
    ) -> Option<ViewportCursor> {
        let rect = ui.available_rect_before_wrap();
        let (start, down, focused, hover) = ui.input(|input| {
            let start = input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } if matches!(
                    button,
                    egui::PointerButton::Primary
                        | egui::PointerButton::Secondary
                        | egui::PointerButton::Middle
                ) =>
                {
                    Some((*pos, *button))
                }
                _ => None,
            });
            (
                start,
                self.view_grid
                    .pointer
                    .is_some_and(|press| input.pointer.button_down(press.button)),
                self.uninterrupted_input(input),
                input.pointer.hover_pos(),
            )
        });
        if !focused {
            // Restore split positions before auto-fitting cameras for this frame.
            self.cancel_divider_drag();
            #[cfg(not(target_arch = "wasm32"))]
            self.interrupt_trace();
            self.texture_position.interrupt_drag();
            self.view_grid.pointer = None;
            self.cancel_native_line();
            if !self.busy {
                self.cancel_transform();
            }
            self.viewport.cancel_model_press();
        }
        let (panes, bars) = arrange(
            self.view_grid.layout,
            self.view_grid.lines,
            self.view_grid.expanded,
            rect,
        );
        let blocked = self.document_modal()
            || self.delivery.modal()
            || self.confirm.is_some()
            || self.tools_open
            || self.dialog.is_some()
            || self.scene_transition_active();
        let current = self.viewport.slot();
        let notice = panes[current]
            .filter(|_| playback.is_none() && self.viewport.shows_model() && self.is_native())
            .and_then(|pane| self.box_notice_rect(ui, pane));
        // The canvas also handles raw presses. Keep a notice gesture out of the model
        // through release, even when the pointer drifts off the button.
        // An open menu still needs its originating viewport response when
        // the pointer crosses the notice on the way to a menu item.
        let popup_open = egui::Popup::is_any_open(ui.ctx());
        let over_notice = !popup_open
            && self.view_grid.pointer.is_none()
            && notice.is_some_and(|rect| {
                start
                    .map(|(point, _)| point)
                    .or(hover)
                    .is_some_and(|point| rect.contains(point))
            });
        if over_notice && let Some((_, button)) = start {
            self.view_grid.notice_press = Some(button);
        }
        let notice_input = over_notice || self.view_grid.notice_press.is_some();
        if !focused
            || self
                .view_grid
                .notice_press
                .is_some_and(|b| ui.input(|i| !i.pointer.button_down(b)))
        {
            self.view_grid.notice_press = None;
        }
        let on_pane = |position: Pos2| {
            panes
                .iter()
                .position(|pane| pane.is_some_and(|pane| pane.contains(position)))
        };
        if focused && self.view_grid.pointer.is_none()
            && !notice_input
            && !blocked
            && self.view_grid.dragging.is_none()
            && !egui::Popup::is_any_open(ui.ctx())
            && let Some((point, button)) = start
            && !bars.iter().any(|bar| bar.rect.contains(point))
            && ui.ctx().layer_id_at(point) == Some(ui.layer_id())
            && let Some(slot) = on_pane(point)
        {
            let activated = self.viewport.slot() != slot;
            self.activate_pane(slot);
            // Allow retyping the angle until the next modeling press. Start
            // that press as Move so a drag can supply its own reference.
            #[cfg(not(target_arch = "wasm32"))]
            if button == egui::PointerButton::Primary
                && self.rotating_from_move
                && self.tool == Tool::Rotate
                && matches!(self.gesture, super::Gesture::Idle)
                && focused
                && !self.busy
                && playback.is_none()
                && !self.viewport.cube_at(point)
            {
                let copy = self.alternate_mode;
                self.set_tool(Tool::Move);
                self.alternate_mode = copy;
            }
            self.view_grid.pointer = Some(PanePress {
                slot,
                button,
                activated,
            });
        }
        // A captured release still has its own endpoint when the cursor
        // leaves after mouse-up. An earlier interruption revoked capture.
        let finishing_grip = self.view_grid.pointer.is_some_and(|press| {
            press.button == egui::PointerButton::Primary && ui.input(|i| i.pointer.primary_released())
        });
        self.check_box_grip(focused && !blocked && (hover.is_some() || finishing_grip));
        let active = self.viewport.slot();
        #[cfg(windows)]
        self.navigate_ndof(
            focused
                && !blocked
                && !self.busy
                && playback.is_none()
                && self.view_grid.dragging.is_none()
                && !egui::Popup::is_any_open(ui.ctx()),
            panes[active],
        );
        let visible = std::array::from_fn(|slot| {
            panes[slot].is_some()
                && if slot == active
                    && let Some(source) = playback
                {
                    source.shows_model()
                } else {
                    self.lookup_pane(slot).is_some_and(Viewport::shows_model)
                }
        });
        self.sync_gpu_panes(render, visible);
        let owner = self.view_grid.pointer.map(|press| press.slot);
        // Keep rendering the originating pane's menu when it extends across a
        // divider. A hover on the adjoining pane must not receive the click.
        let pointing = owner
            .or_else(|| egui::Popup::is_any_open(ui.ctx()).then_some(active))
            .or_else(|| hover.and_then(on_pane));
        crate::viewport::set_typed_value(ui.ctx(), &self.value_text);
        let lock = self.viewport.axis_lock;
        let mut input: Option<(usize, ViewportResponse)> = None;
        let mut cursor = None;
        // Resolve the pointer's transform once. Every pane paints that matrix in the same frame.
        let slots = pointing
            .into_iter()
            .chain((0..panes.len()).filter(|slot| Some(*slot) != pointing));
        for slot in slots {
            let Some(pane) = panes[slot] else {
                continue;
            };
            self.swap_pane(slot);
            self.viewport.axis_lock = lock;
            self.viewport.line_inference = self.is_native().then_some(self.line_inference);
            self.viewport.line_locks = self.line_locks;
            let mut view_ui = ui.new_child(
                UiBuilder::new()
                    // The pointed pane paints first. A new paint order must not change
                    // the widget that owns a press, drag or release in this slot.
                    .id(ui.id().with(("model_pane", slot)))
                    .max_rect(pane)
                    .layout(Layout::top_down(Align::Min)),
            );
            view_ui.set_clip_rect(pane.intersect(ui.clip_rect()));
            if slot == active
                && let Some(source) = playback
            {
                self.viewport.show_capture_source(&mut view_ui, source);
                continue;
            }
            let interactive = focused && !blocked
                && !notice_input
                && self.view_grid.dragging.is_none()
                && pointing == Some(slot);
            let response = self.render_model_pane(
                &mut view_ui,
                interactive,
                owner == Some(slot),
                slot == active,
            );
            #[cfg(not(target_arch = "wasm32"))]
            self.draw_solid_inspector(&view_ui, slot == active);
            #[cfg(not(target_arch = "wasm32"))]
            let response = {
                let mut response = response;
                let pointer = if response.hover_delete.is_some() || response.hover_delete_group.is_some() {
                    ui.input(|i| i.pointer.hover_pos())
                } else {
                    None
                };
                if self.draw_site(&view_ui, pointer) {
                    response.hover_delete = None;
                    response.hover_delete_group = None;
                }
                response
            };
            if response.cursor.is_some() {
                cursor = response.cursor;
            }
            if interactive {
                self.line_locks = self.viewport.line_locks;
                input = Some((slot, response));
            }
        }
        self.swap_pane(active);
        self.show_dividers(ui, rect, bars, focused);
        let release = self
            .view_grid
            .pointer
            .is_some_and(|press| ui.input(|i| i.pointer.button_released(press.button)));
        let activated = self.view_grid.pointer.is_some_and(|press| press.activated);
        if release || (start.is_none() && !down) {
            self.view_grid.pointer = None;
        }
        if self.has_multiple_views() {
            for (slot, pane) in panes.into_iter().enumerate() {
                if let Some(rect) = pane {
                    self.view_chip(ui, slot, rect);
                }
            }
        }
        if let Some(rect) = notice
            && active == current
        {
            self.box_notice(
                ui,
                active,
                rect,
                !blocked
                    && !popup_open
                    && self.view_grid.dragging.is_none()
                    && self.view_grid.pointer.is_none(),
            );
        }
        if let Some((slot, mut response)) = input {
            if slot == self.viewport.slot() {
                // An empty click that activates another pane must not close
                // the editing context. A subsequent outside click still exits.
                if activated && self.tool == Tool::Select && response.outside_group {
                    response.clicked = false;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if !activated && !blocked && !popup_open && !self.tracing_path()
                    && (response.hover_delete.is_some() || response.hover_delete_group.is_some())
                {
                    self.request_hover_removal(ui.ctx(), response.hover_delete, response.hover_delete_group);
                    return cursor;
                }
                if let Some(context) = response.context.take() {
                    self.viewport_menu(
                        &context,
                        response.context_target.take(),
                        response.texture_context.take(),
                        response.plane_pick,
                    );
                }
                self.accept_viewport(ui.ctx(), response);
            } else {
                // A hover updates the typed value and preview without changing the camera target of commands.
                response.clicked = false;
                response.box_hits = None;
                response.box_guides.clear();
                response.box_leaders.clear();
                response.box_dimensions.clear();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    response.leader_action = None;
                    response.move_turn = None;
                }
                response.boundary_pick = None;
                response.drag_anchor = None;
                response.transform_released = false;
                response.erase_ids.clear();
                if let Some(pointer) = response.texture_pointer.as_mut() {
                    pointer.press = None;
                    pointer.release = false;
                }
                self.accept_viewport(ui.ctx(), response);
            }
        } else if self.tool == Tool::Bevel {
            self.bevel.clear_hover();
        }
        cursor
    }

    fn render_model_pane(
        &mut self,
        ui: &mut Ui,
        interactive: bool,
        owns_pointer: bool,
        _active: bool,
    ) -> ViewportResponse {
        #[cfg(not(target_arch = "wasm32"))]
        if _active && self.blender_canvas(ui) {
            return ViewportResponse::default();
        }
        let outline: SelectionOutline = self
            .imports
            .navigation
            .selection_outline
            .unwrap_or_default();
        #[cfg(any(debug_assertions, feature = "qa-benchmark"))]
        let outline = self.benchmark_outline().unwrap_or(outline);
        self.viewport.selection_outline = outline;
        let tool = if !self.busy && let Some(preview) = self.texture_position.preview() {
            ViewportTool::TexturePosition(preview)
        } else if !self.busy && let Some(tool) = self.precise_scale_viewport_tool() {
            tool
        } else if !self.busy && let Some(tool) = self.solid_viewport_tool() {
            tool
        } else if !self.busy && self.tool == Tool::Flip {
            ViewportTool::Flip(self.viewport.axis_lock)
        } else if !interactive || self.part_copy_blocked {
            ViewportTool::Select
        } else if self.busy {
            match self.tool {
                Tool::Orbit => ViewportTool::Orbit,
                Tool::Pan => ViewportTool::Pan,
                Tool::Zoom => ViewportTool::Zoom,
                Tool::ZoomWindow => ViewportTool::ZoomWindow,
                _ => ViewportTool::Select,
            }
        } else if self.follow_me.is_some() {
            ViewportTool::FollowMe
        } else if self.tool == Tool::Bevel {
            self.bevel.viewport_tool()
        } else if let Some(tool) = self.annotation_viewport_tool() {
            tool
        } else if let Some(tool) = self.north.viewport_tool() {
            tool
        } else if let Some(tool) = self.reference_image.viewport_tool() {
            tool
        } else if self.paste_pending {
            self.paste_reference().map_or(ViewportTool::Select, ViewportTool::Paste)
        } else if self.component_placement_active() || self.solid_text_placement() {
            ViewportTool::GuidePoint
        } else {
            Self::view_tool(
                self.tool,
                &self.gesture,
                self.radial_sides(),
                self.alternate_mode,
                self.scale_uniform,
            )
        };
        #[cfg(not(target_arch = "wasm32"))]
        let tool = if self.walkthrough.open() {
            ViewportTool::Walkthrough
        } else if self.is_native() && self.paint_edges && matches!(tool, ViewportTool::Paint) {
            ViewportTool::PaintEdges
        } else if interactive && self.tracing_path() {
            ViewportTool::GeoPath
        } else if matches!(tool, ViewportTool::Erase(_)) && self.edit_path.is_empty() {
            ViewportTool::Erase(self.site.eraser_paths(self.modeling.revision()))
        } else if interactive {
            self.terrain_viewport_tool().unwrap_or(tool)
        } else {
            tool
        };
        let selection: &[String] = match (&self.gesture, self.busy) {
            (super::Gesture::Move { ids, .. } | super::Gesture::Rotate { ids, .. }, false) => {
                ids.as_slice()
            }
            _ => &self.selected,
        };
        self.viewport.plane_hint = self.plane.hint(&self.viewport);
        self.viewport.rectangle_lock = self.plane.rectangle;
        self.viewport.rotated_baseline = self.plane.rotated_baseline;
        #[cfg(not(target_arch = "wasm32"))]
        self.viewport.arc_start.clone_from(&self.plane.arc_start);
        let copy = self.alternate_mode
            || (self.tool == Tool::Extrude && ui.input(|i| i.modifiers.ctrl));
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.viewport
                .selected_leaders
                .clone_from(&self.annotations.selected_labels);
            self.viewport
                .selected_dimensions
                .clone_from(&self.annotations.selected_dimensions);
            self.viewport.plugin_input = interactive && self.plugin_tool_active() && !self.busy;
        }
        let selectable = self.is_native() && self.edit_path.is_empty() && !self.busy;
        #[cfg(not(target_arch = "wasm32"))]
        let picking_move_base = matches!(tool, ViewportTool::Move(None));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let active_image = matches!(self.gesture, super::Gesture::Idle | super::Gesture::MoveReference { .. }
                | super::Gesture::Scale { image: Some(_), .. }
                | super::Gesture::Rotate { selection: Some(super::modeling_tools::RotationTarget::Image(_)), .. });
            self.viewport.reference_motion = (selectable && active_image
                && matches!(tool, ViewportTool::Move(_) | ViewportTool::Rotate { .. } | ViewportTool::Scale { .. })
                && (!matches!(tool, ViewportTool::Scale { .. }) || self.reference_selection().iter().all(|p| self.can_edit_reference(p)))
                && selection.is_empty() && self.part_selection.is_none() && self.edit_instances.is_none()
                && self.selected_guides.is_empty() && self.hidden_selection.is_empty()
                && self.annotations.selected_plane.is_none()
                && self.annotations.selected_labels.is_empty() && self.annotations.selected_dimensions.is_empty())
                .then(|| crate::viewport::ReferenceMotion {
                    materials: self.reference_selection().iter().map(|p| p.material.clone()).collect(),
                    start: match &self.gesture {
                        super::Gesture::MoveReference { grip, .. } => Some(grip.anchor),
                        _ => None,
                    },
                    target: self.value_point,
                    turn: match &self.gesture {
                        super::Gesture::Rotate { center, preview_angle: Some(angle), .. } => Some((*center, *angle)),
                        _ => None,
                    },
                });
        }
        let response = self.viewport.show_parts(
            ui,
            selection,
            tool,
            interactive,
            owns_pointer,
            &mut self.transform_preview,
            copy,
            &self.selected_guides,
            self.part_selection.as_ref(),
            match &self.gesture {
                super::Gesture::Rotate { outline, .. } => outline.as_deref(),
                _ => None,
            },
            crate::viewport::SectionDisplay {
                overlay: self.annotations.box_overlay().or_else(||self.gesture.section_overlay())
                    .or_else(|| self.drafting.brick_overlay(self.session.as_deref(), self.modeling.revision())),
                selected: self.annotations.selected_plane,
                selectable,
            },
        );
        // Each live pane shows the selection even while the pointer is in
        // the inspector. Use its own camera and clip before tool overlays.
        #[cfg(not(target_arch = "wasm32"))]
        if self.viewport.shows_model()
            && response
                .context
                .as_ref()
                .is_some_and(|canvas| ui.is_rect_visible(canvas.rect))
        {
            for selected in self.reference_selection() {
                self.viewport
                    .draw_selected_reference(ui.painter(), &selected.material);
            }
        }
        if response.lens_changed {
            self.cancel_lens_input();
            self.mark_document_changed();
            ui.ctx().request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.walkthrough.open() && _active
            && let Some(in_view) = response.context.as_ref()
        {
            self.walkthrough_pane(ui, in_view, interactive, owns_pointer);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut response = self.plugin_overlay(ui, response, _active);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let pointer = (interactive && self.is_native() && !self.busy
                && picking_move_base && self.reference_selection().is_empty() && response.reference_pick.is_none()
                && self.tool == Tool::Move && matches!(self.gesture, super::Gesture::Idle)
                && self.edit_instances.is_none() && self.part_selection.is_none()
                && self.selected_guides.is_empty() && self.hidden_selection.is_empty()
                && self.annotations.selected_labels.is_empty() && self.annotations.selected_dimensions.is_empty()
                && !response.transform_released && response.section_grab.is_none()
                && ui.input(|i| i.focused && !i.pointer.middle_down()))
                .then(|| response.context.as_ref()?.hover_pos()).flatten();
            let grip = self.viewport.move_turn_grip(ui.painter(), pointer,
                |id| self.outliner_groups.iter().any(|o| o.id == id && !o.billboard && !o.hidden && !o.locked),
                &self.selected);
            if grip.is_some() && matches!(response.cursor, Some(crate::viewport::ViewportCursor::Tool)) {
                response.cursor = Some(crate::viewport::ViewportCursor::TurnGrip);
            }
            if response.clicked {
                response.move_turn = grip;
            }
        }
        if self.follow_me.is_some() && !self.busy {
            self.follow_me_pane(ui, &response, interactive, _active);
        }
        let marks = self.join_segments.marks();
        if !marks.is_empty() {
            self.viewport.draw_join_marks(ui.painter(), marks);
        }
        if let Some(focused) = self.focused_object.as_deref()
            && self.objects.iter().any(|object| object.id == focused && object.locked)
        {
            self.viewport.draw_locked_focus(ui.painter(), focused);
        }
        if interactive {
            #[cfg(not(target_arch = "wasm32"))]
            if self.tracing_path() && _active && !self.busy {
                self.trace_pointer(ui, &response);
            }
            self.paint_north(ui, &response);
            self.paint_reference_placement(ui, &response);
            self.paint_component_preview(ui, &response);
            self.paint_solid_text_placement(ui, &response);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.draw_terrain_route(ui, &response);
        response
    }

    fn box_notice_rect(&self, ui: &Ui, pane: Rect) -> Option<Rect> {
        let (_, name) = self.active_section_box()?;
        let top = if self.has_multiple_views() { 54. } else { 12. };
        let available = pane.width() - 116.;
        if available < 72. || pane.height() < top + 42. {
            return None;
        }
        let width = ui
            .painter()
            .layout_no_wrap(
                name.to_owned(),
                egui::FontId::proportional(15.),
                chrome::colors(ui).ink,
            )
            .size()
            .x;
        Some(Rect::from_min_size(
            pane.min + Vec2::new(12., top),
            Vec2::new((width + 46.).clamp(72., available.min(280.)), 32.),
        ))
    }

    fn box_notice(&mut self, ui: &mut Ui, slot: usize, rect: Rect, enabled: bool) {
        let Some((id, name)) = self.active_section_box() else {
            return;
        };
        // A press must never stop a replacement box after undo or a document switch.
        let key = ui.id().with((
            "box-notice",
            slot,
            self.session.as_deref(),
            self.modeling.revision(),
            id,
        ));
        let mut chip = ui.new_child(UiBuilder::new().id(key).max_rect(rect));
        chip.set_clip_rect(rect.intersect(ui.clip_rect()));
        let stop = chip.add_enabled(
            enabled && self.enabled(Action::ToggleSectionBox, ui.ctx()),
            egui::Button::new(RichText::new(format!("×  {name}")).size(15.))
                .min_size(rect.size())
                .fill(chrome::colors(ui).panel)
                .truncate(),
        );
        chip.painter().vline(
            stop.rect.left() + 1.,
            stop.rect.y_range(),
            Stroke::new(2_f32, chrome::colors(ui).marker),
        );
        #[cfg(feature = "qa-benchmark")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-box-notice"), stop.rect.center()));
        if stop
            .on_hover_text(format!(
                "{} · {}",
                name,
                self.t("Stop cutting with this box", "停用此剖切盒")
            ))
            .clicked()
        {
            self.run(ui.ctx(), Action::ToggleSectionBox);
        }
    }

    fn view_chip(&mut self, ui: &mut Ui, slot: usize, rect: Rect) {
        let active = slot == self.viewport.slot();
        let pane = if active {
            &self.viewport
        } else {
            self.view_grid.hidden[slot].as_ref().unwrap()
        };
        let camera = pane.standard_view();
        let action = camera.map_or(
            if pane.two_point() {
                Action::TwoPoint
            } else if pane.perspective() {
                Action::Perspective
            } else {
                Action::Parallel
            },
            Action::Standard,
        );
        let label = camera.map_or_else(
            || {
                if pane.two_point() {
                    return self.t("Two-point", "两点透视");
                }
                self.t(
                    if pane.perspective() {
                        "Perspective"
                    } else {
                        "Parallel"
                    },
                    if pane.perspective() {
                        "透视"
                    } else {
                        "平行"
                    },
                )
            },
            |side| {
                let (_, en, zh, _) = side.properties();
                self.t(en, zh)
            },
        );
        let label = if pane.locked {
            format!("{label} · {}", self.t("Locked", "已锁定"))
        } else {
            label.to_owned()
        };
        let mut chip = ui.new_child(UiBuilder::new().id_salt(("view_chip", slot)).max_rect(
            Rect::from_min_size(
                rect.min + Vec2::new(12.0, 12.0),
                Vec2::new((rect.width() - 24.0).max(1.0), 34.0),
            ),
        ));
        chip.set_clip_rect(rect.intersect(ui.clip_rect()));
        let response = chip.add_enabled(
            !self.busy,
            egui::Button::new(RichText::new(format!("{label}  ⌄")).size(16.0))
                .min_size(Vec2::new(68.0, 34.0))
                .wrap_mode(egui::TextWrapMode::Extend)
                .fill(if active { chrome::colors(ui).active } else { chrome::colors(ui).panel }),
        );
        if active {
            chip.painter().vline(
                response.rect.left(),
                response.rect.y_range(),
                Stroke::new(2.0_f32, chrome::colors(ui).marker),
            );
        }
        if response.clicked() {
            self.activate_pane(slot);
        }
        egui::Popup::menu(&response).show(|menu| {
            for option in [Action::Perspective, Action::TwoPoint, Action::Parallel]
                .into_iter()
                .chain(CubeFace::ALL.into_iter().map(Action::Standard))
            {
                if menu
                    .add_enabled(
                        self.enabled(option, menu.ctx()),
                        egui::Button::new(option.label(self)).selected(option == action),
                    )
                    .clicked()
                {
                    self.run(menu.ctx(), option);
                    menu.close();
                }
            }
            menu.separator();
            menu.menu_button(self.t("Face style", "面样式"), |menu| {
                for (style, en, zh) in [
                    (FaceMode::Textures, "Shaded with textures", "纹理着色"),
                    (FaceMode::Shaded, "Shaded", "着色"),
                    (FaceMode::HiddenLine, "Hidden line", "隐藏线"),
                    (FaceMode::Monochrome, "Monochrome", "单色"),
                    (FaceMode::Wireframe, "Wireframe", "线框"),
                ] {
                    if menu
                        .selectable_label(self.viewport.face_mode() == style, self.t(en, zh))
                        .clicked()
                    {
                        self.edit(
                            menu.ctx(),
                            json!({"op":"appearance_set", "style":{"face_mode":style}}),
                        );
                        menu.close();
                    }
                }
            });
            for option in [Action::LockView, Action::ExpandView] {
                let button = egui::Button::new(option.label(self))
                    .selected(option == Action::LockView && self.viewport.locked);
                if menu
                    .add_enabled(self.enabled(option, menu.ctx()), button)
                    .on_hover_text(self.shortcuts.label(option, menu.ctx()))
                    .clicked()
                {
                    self.run(menu.ctx(), option);
                    menu.close();
                }
            }
        });
    }
}

fn axis_id(axis: Axis) -> usize {
    match axis {
        Axis::Columns => 0,
        Axis::Rows(index) => index + 1,
        Axis::Cross => 3,
    }
}

fn layout_icon(ui: &Ui, center: Pos2, layout: ViewLayout) {
    let rect = Rect::from_center_size(center, Vec2::new(23.0, 16.0));
    let stroke = Stroke::new(1.1_f32, chrome::colors(ui).ink);
    ui.painter()
        .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
    let columns = layout.columns();
    let x = rect.left() + rect.width() * layout.defaults().columns;
    if columns.len() == 2 {
        ui.painter().vline(x, rect.y_range(), stroke);
    }
    for (column, cells) in columns.iter().enumerate() {
        if cells.len() == 2 {
            let edges = if columns.len() == 1 {
                rect.x_range()
            } else if column == 0 {
                egui::Rangef::new(rect.left(), x)
            } else {
                egui::Rangef::new(x, rect.right())
            };
            ui.painter().hline(edges, rect.center().y, stroke);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_overview_is_session_only_and_never_overrides_a_saved_pose() {
        let view = Viewport::empty(MAIN);
        let pane = PaneHome {
            camera: view.camera_pose(),
            style: None,
            locked: false,
            follows_canvas: view.follows_canvas(),
        };
        assert!(pane.follows_canvas);
        let value = serde_json::to_value(pane).unwrap();
        assert!(value.get("follows_canvas").is_none());
        let saved: PaneHome = serde_json::from_value(value).unwrap();
        assert!(!saved.follows_canvas);
        assert!(pane.camera.same_framing(&saved.camera));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn split_snapshots_use_the_actual_pane_and_never_bleed_across_dividers() {
        let ctx = egui::Context::default();
        let window = Rect::from_min_size(Pos2::new(10., 20.), Vec2::new(1300., 900.));
        let canvas = Rect::from_min_size(Pos2::new(140., 173.), Vec2::new(1000., 660.));
        let lines = Lines {
            columns: 0.61,
            rows: [0.40, 0.58],
        };
        let (four, _) = arrange(ViewLayout::Four, lines, None, canvas);
        let mut panes: Vec<_> = (0..4).map(Viewport::empty).collect();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new())
                    .show(ctx, |ui| {
                        for (slot, pane) in panes.iter_mut().enumerate() {
                            let bounds = four[slot].unwrap();
                            let mut child = ui.new_child(UiBuilder::new().max_rect(bounds));
                            child.set_clip_rect(bounds);
                            pane.show_pane(
                                &mut child, &[], ViewportTool::Select, false, false, &mut None, false,
                            );
                        }
                    });
            },
        );
        let mut ids = std::collections::HashSet::new();
        let mut occupied = Vec::new();
        for (slot, pane) in panes.iter().enumerate() {
            let frame = pane.observed_frame().unwrap();
            assert!(ids.insert(frame.viewport));
            let layout = frame.camera.layout;
            let visible = layout.visible().unwrap();
            let origin = four[slot].unwrap().min - window.min;
            assert_eq!(visible.origin, [f64::from(origin.x), f64::from(origin.y)]);
            for &other in &occupied {
                assert!(visible.intersection(other).is_none());
            }
            occupied.push(visible);
        }
    }

    #[test]
    fn layout_preserves_slot_geometry_and_restores_hidden_panes() {
        let canvas = Rect::from_min_size(Pos2::new(140., 173.), Vec2::new(1000., 660.));
        let lines = Lines {
            columns: 0.61,
            rows: [0.40, 0.58],
        };
        let (split, _) = arrange(ViewLayout::Two, lines, None, canvas);
        assert_eq!(split[MAIN].unwrap().min, canvas.min);
        assert!(split[0].unwrap().left() > split[MAIN].unwrap().right());
        let (four, dividers) = arrange(ViewLayout::Four, lines, None, canvas);
        assert_eq!(dividers.len(), 3);
        assert!(four[0].unwrap().height() < four[MAIN].unwrap().height());
        let (expanded, handles) = arrange(ViewLayout::Four, lines, Some(2), canvas);
        assert_eq!(expanded, [None, None, Some(canvas), None]);
        assert!(handles.is_empty());
        assert_eq!(arrange(ViewLayout::Four, lines, None, canvas).0, four);
    }
}
