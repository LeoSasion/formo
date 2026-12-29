use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

use eframe::egui::{
    self, Align, Align2, Context, FontId, Key, Layout, Rect, RichText, Stroke, Ui, Vec2,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{Action, Workbench};
use crate::{
    api::{self, AnimationPlan, SavedRender, SceneAnimation, Update},
    chrome::{self, CANVAS, INK},
    viewport::{CaptureFrame, CaptureSource},
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "presentation_native.rs"]
mod native;

const PREVIEW_FPS: u32 = 30;
const THUMBNAIL_SIZE: [u32; 2] = [160, 90];

struct Screen {
    source: CaptureSource,
    view: Option<String>,
    loading: Option<String>,
}

enum Playback {
    Scene { id: String, source: CaptureSource },
    Preview,
    Presentation,
}

struct Run {
    kind: Playback,
    plan: Option<AnimationPlan>,
    started: Option<f64>,
    paused: Option<f64>,
    #[cfg(not(target_arch = "wasm32"))]
    waiting: Option<usize>,
}

fn frame_index(plan: &AnimationPlan, kind: &Playback, elapsed: f64) -> usize {
    let progress = (elapsed * f64::from(plan.fps) + 1e-7) as usize;
    let last = plan.frames.len() - 1;
    if matches!(kind, Playback::Presentation) && last > 0 {
        progress % last
    } else {
        progress.min(last)
    }
}

enum Media {
    #[cfg(not(target_arch = "wasm32"))]
    PlaybackSource(String, Result<CaptureSource, String>),
    #[cfg(not(target_arch = "wasm32"))]
    ThumbnailSource(String, Result<CaptureSource, String>),
    Scene(String, Result<SavedRender, String>),
    Plan(u64, Result<AnimationPlan, String>),
    Thumbnail(String, Result<CaptureFrame, String>),
}

pub(super) struct Presentation {
    screen: Option<Screen>,
    run: Option<Run>,
    frame: Option<CaptureSource>,
    pub(super) preview_view: Option<String>,
    animation_panel: bool,
    timing_draft: Option<SceneAnimation>,
    sources: HashMap<String, Result<CaptureSource, String>>,
    loading: HashSet<String>,
    thumbnails: HashMap<String, Option<egui::TextureHandle>>,
    rendering_thumbnail: bool,
    #[cfg(not(target_arch = "wasm32"))]
    fallback_style: Option<formo_api::SceneStyle>,
    generation: u64,
    run_id: u64,
    media: (Sender<(u64, Media)>, Receiver<(u64, Media)>),
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            screen: None,
            run: None,
            frame: None,
            preview_view: None,
            animation_panel: false,
            timing_draft: None,
            sources: HashMap::new(),
            loading: HashSet::new(),
            thumbnails: HashMap::new(),
            rendering_thumbnail: false,
            #[cfg(not(target_arch = "wasm32"))]
            fallback_style: None,
            generation: 0,
            run_id: 0,
            media: mpsc::channel(),
        }
    }
}

impl Presentation {
    pub(super) fn stop(&mut self) {
        self.run = None;
        self.frame = None;
        self.preview_view = None;
    }

    fn request<T: DeserializeOwned>(
        &self,
        ctx: &Context,
        request: api::Request,
        result: impl FnOnce(Result<T, String>) -> Media + Send + 'static,
    ) {
        let sender = self.media.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        api::fetch(request, move |bytes| {
            let value =
                bytes.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            if sender.send((generation, result(value))).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

impl Workbench {
    pub(super) fn reset_animation_media(&mut self) {
        let state = &mut self.presentation;
        state.generation += 1;
        state.screen = None;
        state.timing_draft = None;
        state.stop();
        state.sources.clear();
        state.loading.clear();
        state.thumbnails.clear();
        state.rendering_thumbnail = false;
    }

    fn fetch_render_scene(&mut self, ctx: &Context, id: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.request_native_source(ctx, id, false);
            return;
        }
        let Some(url) = self.session_url("render-scene") else {
            return;
        };
        let state = &mut self.presentation;
        if !state.sources.contains_key(id) && state.loading.insert(id.to_owned()) {
            let url = format!("{url}?view={id}");
            let id = id.to_owned();
            state.request(ctx, api::Request::get(url), move |result| {
                Media::Scene(id, result)
            });
        }
    }

    fn request_run(&mut self, ctx: &Context, kind: Playback, options: Value) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.presentation.stop();
            let plan = match self.native_plan(&kind) {
                Ok(plan) => plan,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            };
            if let Some(screen) = self.presentation.screen.as_mut() {
                screen.loading = None;
            }
            self.presentation.run = Some(Run {
                kind,
                plan: Some(plan),
                started: None,
                paused: None,
                waiting: None,
            });
            self.advance_scene_playback(ctx);
            ctx.request_repaint();
            return;
        }
        let Some(url) = self.session_url("animation-plan") else {
            return;
        };
        let state = &mut self.presentation;
        state.stop();
        state.run_id += 1;
        let run_id = state.run_id;
        state.run = Some(Run {
            kind,
            plan: None,
            started: None,
            paused: None,
            #[cfg(not(target_arch = "wasm32"))]
            waiting: None,
        });
        state.request(ctx, api::json_request(url, options), move |result| {
            Media::Plan(run_id, result)
        });
    }

    pub(super) fn try_animate_scene(&mut self, ctx: &Context, id: &str) -> bool {
        self.presentation.stop();
        if self.busy
            || !self.animation.enabled
            || self.animation.transition <= 0.0
            || !self.viewport.has_rect()
            || self.viewport.locked
            || self.current_view.as_deref() == Some(id)
            || !self
                .views
                .iter()
                .any(|view| view.id == id && view.camera.is_some())
        {
            return false;
        }
        let source = self.viewport.capture_source();
        let options = json!({"fps": PREVIEW_FPS, "view": id, "camera": source.pose});
        self.request_run(
            ctx,
            Playback::Scene {
                id: id.to_owned(),
                source,
            },
            options,
        );
        true
    }

    pub(super) fn preview_active(&self) -> bool {
        self.presentation
            .run
            .as_ref()
            .is_some_and(|run| matches!(run.kind, Playback::Preview))
    }

    #[cfg(any(test, feature = "qa-benchmark"))]
    pub(super) fn playback_status(&self) -> (Option<&str>, bool) {
        let state = &self.presentation;
        (
            state
                .screen
                .as_ref()
                .and_then(|s| s.view.as_deref())
                .or(state.preview_view.as_deref()),
            state.run.as_ref().is_some_and(|r| r.paused.is_some()),
        )
    }

    pub(super) fn start_scene_preview(&mut self, ctx: &Context, in_presentation: bool) {
        let current = if in_presentation {
            self.presentation
                .screen
                .as_ref()
                .and_then(|screen| screen.view.as_ref())
        } else {
            self.current_view.as_ref()
        };
        let mut values = json!({"fps": PREVIEW_FPS, "loop": in_presentation});
        if let Some(id) = current {
            values["start_view"] = json!(id);
        }
        self.request_run(
            ctx,
            if in_presentation {
                Playback::Presentation
            } else {
                Playback::Preview
            },
            values,
        );
    }

    fn toggle_playback_pause(&mut self, ctx: &Context) {
        if let Some(run) = &mut self.presentation.run {
            let now = ctx.input(|input| input.time);
            if let Some(paused) = run.paused.take() {
                if let Some(start) = &mut run.started {
                    *start += now - paused;
                }
                ctx.request_repaint();
            } else {
                run.paused = Some(now);
            }
        }
    }

    pub(super) fn poll_presentation(&mut self, ctx: &Context) {
        if self.is_native() && self.presentation.screen.is_none() && self.presentation.run.is_some()
        {
            if self.busy
                || !self.edit_path.is_empty()
                || (self.scene_transition_active() && self.viewport.locked)
            {
                self.presentation.stop();
            } else if !self.scene_transition_active()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Space))
            {
                self.toggle_playback_pause(ctx);
            }
        }
        if self.presentation.screen.is_none()
            && self.presentation.run.is_some()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.presentation.stop();
        }
        while let Ok((generation, media)) = self.presentation.media.1.try_recv() {
            let state = &mut self.presentation;
            if state.generation != generation {
                continue;
            }
            match media {
                #[cfg(not(target_arch = "wasm32"))]
                Media::PlaybackSource(id, result) => {
                    state.loading.remove(&id);
                    if state.run.is_some() || state.screen.is_some() {
                        state.sources.insert(id, result);
                    }
                }
                Media::Scene(id, result) => {
                    state.loading.remove(&id);
                    state.sources.insert(
                        id,
                        result.map(|render| {
                            CaptureSource::saved(render.mesh, render.camera, self.viewport.display)
                        }),
                    );
                }
                Media::Plan(run_id, result) if run_id == state.run_id && state.run.is_some() => {
                    match result {
                        Ok(plan) if !plan.frames.is_empty() && plan.fps > 0 => {
                            let run = state.run.as_mut().unwrap();
                            let scenes = if matches!(run.kind, Playback::Scene { .. }) {
                                HashSet::new()
                            } else {
                                plan.frames.iter().map(|frame| frame.view.clone()).collect()
                            };
                            run.plan = Some(plan);
                            for id in scenes {
                                self.fetch_render_scene(ctx, &id);
                            }
                        }
                        Ok(_) => {
                            self.animation_failed(ctx, "The animation contains no frames.".into())
                        }
                        Err(error) => self.animation_failed(ctx, error),
                    }
                }
                Media::Plan(..) => {}
                #[cfg(not(target_arch = "wasm32"))]
                Media::ThumbnailSource(id, result) => {
                    if self.delivery.modal()
                        || self.delivery.busy
                        || !self.viewport.can_capture()
                        || self.panel != super::Panel::Scenes
                        || (!self.scene_browser.thumbnails && !state.animation_panel)
                    {
                        state.rendering_thumbnail = false;
                    } else if let Ok(source) = result {
                        self.render_thumbnail(ctx, &id, source);
                    } else {
                        state.rendering_thumbnail = false;
                        state.thumbnails.insert(id, None);
                    }
                }
                Media::Thumbnail(id, result) => {
                    state.rendering_thumbnail = false;
                    state.thumbnails.insert(
                        id.clone(),
                        result.ok().map(|frame| {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                frame.size.map(|side| side as usize),
                                &frame.rgba,
                            );
                            ctx.load_texture(
                                format!("scene-thumbnail-{id}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        }),
                    );
                    if !self.delivery.modal() && !self.delivery.busy {
                        self.viewport.clear_capture_scene();
                    }
                }
            }
        }
        if self.is_native() && self.presentation.run.is_none() && self.presentation.screen.is_none()
        {
            self.presentation.sources.clear();
            if !self.busy {
                self.stop_scene_transition();
            }
        }
        self.apply_presentation_view();
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && let Some(id) = self
                .presentation
                .screen
                .as_ref()
                .and_then(|s| s.loading.clone())
        {
            self.request_native_source(ctx, &id, false);
        }
        self.advance_scene_playback(ctx);
    }

    fn animation_failed(&mut self, ctx: &Context, error: String) {
        let glide = self.presentation.run.take().and_then(|run| match run.kind {
            Playback::Scene { id, .. } => Some(id),
            _ => None,
        });
        self.presentation.stop();
        if let Some(id) = glide {
            self.command(
                ctx,
                json!({"op": "scene_show", "id": id}),
                Update::SceneShown,
            );
        } else {
            self.error = Some(error);
        }
    }

    fn advance_scene_playback(&mut self, ctx: &Context) {
        let native = self.is_native();
        #[cfg(not(target_arch = "wasm32"))]
        if native && !self.prepare_native_sample(ctx) {
            return;
        }
        let state = &mut self.presentation;
        let Some(run) = &mut state.run else {
            return;
        };
        if run.paused.is_some() {
            return;
        }
        let Some(plan) = &run.plan else {
            return;
        };
        if !native && !matches!(run.kind, Playback::Scene { .. }) && run.started.is_none() {
            for frame in &plan.frames {
                match state.sources.get(&frame.view) {
                    Some(Ok(_)) => (),
                    Some(Err(error)) => {
                        let error = error.clone();
                        self.animation_failed(ctx, error);
                        return;
                    }
                    None => return,
                }
            }
        }
        let now = ctx.input(|input| input.time);
        let start = *run.started.get_or_insert(now);
        let progress = ((now - start) * f64::from(plan.fps)) as usize;
        let last = plan.frames.len() - 1;
        let looping = matches!(run.kind, Playback::Presentation) && last > 0;
        let sample = &plan.frames[frame_index(plan, &run.kind, now - start)];
        let mut source = match &run.kind {
            Playback::Scene { source, .. } => source.clone(),
            _ => state.sources[&sample.view].as_ref().unwrap().clone(),
        };
        source.pose = sample.camera;
        source.update_display(self.viewport.display);
        if let Some(screen) = &mut state.screen {
            screen.source = source;
            screen.view = Some(sample.view.clone());
        } else {
            state.frame = Some(source);
            if matches!(run.kind, Playback::Preview) {
                state.preview_view = Some(sample.view.clone());
            }
        }
        if looping
            || progress < last
            || (native && matches!(run.kind, Playback::Preview) && progress == last)
        {
            ctx.request_repaint_after(Duration::from_secs_f64(1.0 / f64::from(plan.fps)));
        } else if let Some(run) = state.run.take() {
            if let Playback::Scene { id, .. } = run.kind {
                self.command(
                    ctx,
                    json!({"op": "scene_show", "id": id}),
                    Update::SceneShown,
                );
            } else if matches!(run.kind, Playback::Preview) {
                state.stop();
            }
        }
    }

    pub(super) fn scene_playback_source(&self) -> Option<CaptureSource> {
        let mut source = self.presentation.frame.clone()?;
        source.update_display(self.viewport.display);
        Some(source)
    }

    pub(super) fn scene_transition_active(&self) -> bool {
        self.presentation
            .run
            .as_ref()
            .is_some_and(|run| matches!(run.kind, Playback::Scene { .. }))
            || (self.presentation.frame.is_some()
                && self.presentation.preview_view.is_none()
                && self.presentation.screen.is_none())
    }

    pub(super) fn stop_scene_transition(&mut self) {
        if self.scene_transition_active() {
            self.presentation.stop();
        }
    }

    pub(super) fn begin_presentation(&mut self, ctx: &Context) {
        if self.busy || self.session.is_none() {
            return;
        }
        self.error = None;
        self.presentation.stop();
        self.presentation.screen = Some(Screen {
            source: self.viewport.capture_source(),
            view: None,
            loading: None,
        });
        let current = self
            .views
            .iter()
            .filter(|view| view.camera.is_some())
            .find(|view| Some(&view.id) == self.current_view.as_ref())
            .or_else(|| self.views.iter().find(|view| view.camera.is_some()))
            .map(|view| view.id.clone());
        if let Some(id) = current {
            self.select_presentation_view(ctx, &id);
        }
        ctx.request_repaint();
    }

    fn select_presentation_view(&mut self, ctx: &Context, id: &str) {
        self.presentation.stop();
        if self.is_native() {
            self.presentation.sources.retain(|key, _| key == id);
        }
        self.error = None;
        if let Some(screen) = &mut self.presentation.screen {
            screen.loading = Some(id.to_owned());
            self.fetch_render_scene(ctx, id);
            self.apply_presentation_view();
        }
    }

    fn apply_presentation_view(&mut self) {
        let state = &mut self.presentation;
        let Some(screen) = &mut state.screen else {
            return;
        };
        let Some(id) = &screen.loading else {
            return;
        };
        if let Some(source) = state.sources.get(id) {
            match source {
                Ok(source) => {
                    screen.source = source.clone();
                    screen.source.update_display(self.viewport.display);
                    screen.view = Some(id.clone());
                }
                Err(error) => self.error = Some(error.clone()),
            }
            screen.loading = None;
        }
    }

    pub(super) fn presentation_ui(
        &mut self,
        ctx: &Context,
        render: Option<&eframe::egui_wgpu::RenderState>,
    ) -> bool {
        let Some(screen) = &self.presentation.screen else {
            return false;
        };
        #[cfg(windows)]
        self.caption
            .set_drag_regions([Rect::ZERO; 2], ctx.pixels_per_point());
        let mut exit = ctx.input(|input| input.key_pressed(Key::Escape));
        if ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            exit = true;
        }
        let active = screen.loading.clone().or_else(|| screen.view.clone());
        let mut source = screen.source.clone();
        source.update_display(self.viewport.display);
        self.sync_single_gpu_pane(render, source.shows_model());
        let views = self
            .views
            .iter()
            .filter(|view| view.camera.is_some())
            .map(|view| (view.id.clone(), view.name.clone()))
            .collect::<Vec<_>>();
        let index = views.iter().position(|(id, _)| Some(id) == active.as_ref());
        let mut picked = None;
        let mut step = ctx.input(|input| {
            i32::from(input.key_pressed(Key::ArrowRight))
                - i32::from(input.key_pressed(Key::ArrowLeft))
        });
        let mut toggle = ctx.input(|input| input.key_pressed(Key::Space));
        let playing = self
            .presentation
            .run
            .as_ref()
            .is_some_and(|run| run.paused.is_none());
        egui::TopBottomPanel::top("presentation-scenes")
            .exact_height(chrome::VIEW_STRIP_HEIGHT)
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel))
            .show(ctx, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(20.0);
                    ui.label(RichText::new("Esc").color(chrome::colors(ui).muted).size(17.0));
                    exit |= ui
                        .add(
                            egui::Button::new(
                                RichText::new(self.t("Exit Presentation", "退出演示")).size(17.0),
                            )
                            .frame(false),
                        )
                        .clicked();
                    let rect = ui.available_rect_before_wrap();
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(rect)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            ui.add_space(14.0);
                            ui.spacing_mut().item_spacing.x = 0.0;
                            egui::ScrollArea::horizontal()
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        for (id, name) in &views {
                                            let font = if active.as_ref() == Some(id) {
                                                FontId::new(18.0, chrome::heading_family())
                                            } else {
                                                FontId::proportional(18.0)
                                            };
                                            let text = ui.painter().layout_no_wrap(
                                                name.clone(),
                                                font,
                                                chrome::colors(ui).ink,
                                            );
                                            let width = (text.size().x + 40.0).clamp(88.0, 230.0);
                                            let row = scene_button(
                                                ui,
                                                id,
                                                name,
                                                Vec2::new(width, chrome::VIEW_STRIP_HEIGHT),
                                                active.as_ref() == Some(id),
                                            );
                                            ui.painter()
                                                .with_clip_rect(
                                                    row.rect.shrink2(Vec2::new(9.0, 0.0)),
                                                )
                                                .galley(
                                                    row.rect.center() - text.size() / 2.0,
                                                    text,
                                                    chrome::colors(ui).ink,
                                                );
                                            if row.clicked() {
                                                picked = Some(id.clone());
                                            }
                                        }
                                    });
                                });
                        },
                    );
                });
                let bar = ui.max_rect();
                ui.painter().hline(
                    bar.x_range(),
                    bar.bottom() - 0.5,
                    Stroke::new(1.0_f32, chrome::colors(ui).line),
                );
            });
        egui::TopBottomPanel::bottom("presentation-controls")
            .exact_height(chrome::STATUS_HEIGHT)
            .frame(chrome::strip(ctx).fill(chrome::context_colors(ctx).panel))
            .show(ctx, |ui| {
                let bar = ui.max_rect();
                ui.painter()
                    .hline(bar.x_range(), bar.top() + 0.5, Stroke::new(1.0_f32, chrome::colors(ui).line));
                let strip = Rect::from_center_size(bar.center(), Vec2::new(262.0, bar.height()));
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .max_rect(strip)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        let labels = [
                            self.t("Previous Scene", "上一场景"),
                            if playing {
                                self.t("Pause", "暂停")
                            } else {
                                self.t("Play", "播放")
                            },
                            self.t("Next Scene", "下一场景"),
                        ];
                        for (index, label) in labels.into_iter().enumerate() {
                            if playback_button(ui, label, index, playing, views.len() > 1) {
                                match index {
                                    0 => step -= 1,
                                    1 => toggle = true,
                                    _ => step += 1,
                                }
                            }
                        }
                        ui.add_space(9.0);
                        if !views.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {}",
                                    index.map_or(1, |index| index + 1),
                                    views.len()
                                ))
                                .color(chrome::colors(ui).muted)
                                .size(18.0),
                            );
                        }
                    },
                );
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CANVAS))
            .show(ctx, |ui| {
                self.viewport.show_capture_source(ui, &source);
                if let Some(error) = self.error.clone() {
                    let width = (ui.max_rect().width() - 24.0).clamp(24.0, 600.0);
                    let rect = Rect::from_center_size(
                        ui.max_rect().center_top() + egui::vec2(0.0, 30.0),
                        egui::vec2(width, 36.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        egui::Frame::new()
                            .fill(chrome::colors(ui).panel)
                            .stroke(Stroke::new(1.0_f32, chrome::colors(ui).line))
                            .inner_margin(6.0)
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new(error).color(chrome::colors(ui).ink));
                                    if ui.button(self.t("Dismiss", "关闭")).clicked() {
                                        self.error = None;
                                    }
                                })
                            });
                    });
                }
                if self
                    .presentation
                    .screen
                    .as_ref()
                    .is_some_and(|screen| screen.loading.is_some())
                {
                    let rect = Rect::from_center_size(
                        ui.max_rect().center_top() + egui::vec2(0.0, 26.0),
                        Vec2::splat(24.0),
                    );
                    ui.put(rect, egui::Spinner::new());
                }
            });
        if exit {
            self.presentation.stop();
            self.presentation.screen = None;
            ctx.request_repaint();
        } else if let Some(id) = picked {
            self.select_presentation_view(ctx, &id);
        } else if step != 0 && views.len() > 1 {
            let next = (index.map_or(0, |index| index as i32) + step).rem_euclid(views.len() as i32)
                as usize;
            self.select_presentation_view(ctx, &views[next].0);
        } else if toggle && views.len() > 1 {
            if self.presentation.run.is_some() {
                self.toggle_playback_pause(ctx);
            } else {
                self.error = None;
                self.start_scene_preview(ctx, true);
            }
        }
        true
    }

    pub(super) fn animation_panel_open(&self) -> bool {
        self.presentation.animation_panel
    }

    pub(super) fn toggle_animation_panel(&mut self) {
        self.presentation.timing_draft = None;
        self.presentation.animation_panel = !self.presentation.animation_panel;
        if !self.presentation.animation_panel && self.presentation.run.is_some() {
            self.presentation.stop();
        }
    }

    pub(super) fn animation_panel(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.heading(self.t("Scene Animation", "场景动画"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(self.t("Back", "返回")).clicked() {
                    self.toggle_animation_panel();
                }
            });
        });
        ui.add_space(6.0);
        let before = self.animation;
        let mut settings = self.presentation.timing_draft.take().unwrap_or(before);
        let mut dragging = false;
        let enabled = !self.busy && self.presentation.run.is_none();
        ui.add_enabled_ui(enabled, |ui| {
            ui.checkbox(
                &mut settings.enabled,
                self.t("Enable Scene Transitions", "启用场景转场"),
            );
            let seconds = self.t(" s", " 秒");
            egui::Grid::new("scene-timing")
                .num_columns(2)
                .spacing(Vec2::new(16.0, 6.0))
                .show(ui, |ui| {
                    ui.label(self.t("Transition Time", "转场时长"));
                    dragging |= ui
                        .add_enabled(
                            settings.enabled,
                            egui::DragValue::new(&mut settings.transition)
                                .range(0.0..=60.0)
                                .speed(0.1)
                                .fixed_decimals(1)
                                .suffix(seconds)
                                .update_while_editing(false),
                        )
                        .dragged();
                    ui.end_row();
                    ui.label(self.t("Scene Hold", "场景停留"));
                    dragging |= ui
                        .add(
                            egui::DragValue::new(&mut settings.pause)
                                .range(0.0..=60.0)
                                .speed(0.1)
                                .fixed_decimals(1)
                                .suffix(seconds)
                                .update_while_editing(false),
                        )
                        .dragged();
                    ui.end_row();
                });
        });
        if self.is_native() && dragging {
            self.presentation.timing_draft = Some(settings);
        } else if enabled && before != settings {
            self.save_animation(ui.ctx(), settings);
        }
        ui.add_space(9.0);
        ui.separator();
        ui.add_space(8.0);
        let current = self
            .presentation
            .preview_view
            .as_ref()
            .or(self.current_view.as_ref())
            .cloned();
        for view in self.views.clone() {
            if view.camera.is_none() {
                continue;
            }
            let row = scene_button(
                ui,
                &view.id,
                &view.name,
                Vec2::new(ui.available_width(), 81.0),
                current.as_ref() == Some(&view.id),
            );
            let thumb = Rect::from_min_size(
                row.rect.left_center() + Vec2::new(10.0, -32.0),
                Vec2::new(114.0, 64.0),
            );
            self.scene_thumbnail(ui, thumb, &view.id);
            ui.painter().with_clip_rect(row.rect).text(
                row.rect.left_center() + Vec2::new(136.0, 0.0),
                Align2::LEFT_CENTER,
                &view.name,
                FontId::proportional(16.0),
                chrome::colors(ui).ink,
            );
            if row.clicked() && !self.busy {
                self.show_scene(ui.ctx(), &view.id);
            }
            ui.separator();
        }
        ui.add_space(15.0);
        ui.horizontal_wrapped(|ui| {
            let playing = matches!(
                self.presentation.run.as_ref().map(|run| &run.kind),
                Some(Playback::Preview)
            );
            let play = if playing {
                self.t("Stop Preview", "停止预览")
            } else {
                self.t("Play Preview", "播放预览")
            };
            if ui
                .add_enabled(
                    !self.busy && self.views.iter().any(|view| view.camera.is_some()),
                    egui::Button::new(play).min_size(Vec2::new(120.0, 42.0)),
                )
                .clicked()
            {
                if playing {
                    self.presentation.stop();
                } else {
                    self.start_scene_preview(ui.ctx(), false);
                }
            }
            if playing && self.is_native() {
                let paused = self
                    .presentation
                    .run
                    .as_ref()
                    .is_some_and(|r| r.paused.is_some());
                if ui
                    .button(if paused {
                        self.t("Resume", "继续播放")
                    } else {
                        self.t("Pause", "暂停")
                    })
                    .clicked()
                {
                    self.toggle_playback_pause(ui.ctx());
                }
            }
            if self.delivery.video_available || self.is_native() && Action::ExportVideo.visible(self) {
                let action = Action::ExportVideo;
                if ui
                    .add_enabled(
                        self.enabled(action, ui.ctx()),
                        egui::Button::new(
                            RichText::new(if self.is_native() { self.t("Export Animation…", "导出动画…") } else { self.t("Export Video…", "导出视频…") })
                                .color(egui::Color32::WHITE),
                        )
                        .fill(INK)
                        .min_size(Vec2::new(118.0, 42.0)),
                    )
                    .clicked()
                {
                    self.presentation.stop();
                    self.run(ui.ctx(), action);
                }
            }
        });
    }

    fn save_animation(&mut self, ctx: &Context, settings: SceneAnimation) {
        self.edit(
            ctx,
            json!({
                "op": "animation_settings",
                "enabled": settings.enabled,
                "transition": settings.transition,
                "pause": settings.pause,
            }),
        );
    }

    // Older views inherit the present pane style. A pane switch or a direct
    // change to that style need not advance the document revision.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn sync_scene_thumbnails(&mut self) {
        if self.is_native() && self.views.iter().any(|v| v.style.is_none()) {
            let current = self.native_style();
            if self.presentation.fallback_style != Some(current) {
                self.reset_animation_media();
                self.presentation.fallback_style = Some(current);
            }
        }
    }

    #[cfg(all(not(target_arch = "wasm32"), any(test, feature = "qa-benchmark")))]
    pub(super) fn scene_thumbnail_ready(&self, id: &str) -> bool {
        self.presentation
            .thumbnails
            .get(id)
            .is_some_and(Option::is_some)
    }

    pub(super) fn scene_thumbnail(&mut self, ui: &Ui, area: Rect, id: &str) {
        match self.presentation.thumbnails.get(id) {
            Some(Some(image)) => {
                ui.painter().image(
                    image.id(),
                    area,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            None if ui.is_rect_visible(area) => self.queue_thumbnail(ui.ctx(), id),
            Some(None) if self.is_native() => {
                ui.painter().text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    self.t("Unavailable", "无法预览"),
                    FontId::proportional(11.),
                    chrome::colors(ui).muted,
                );
            }
            _ => (),
        }
    }

    fn queue_thumbnail(&mut self, ctx: &Context, id: &str) {
        let state = &mut self.presentation;
        if state.rendering_thumbnail
            || !self.viewport.can_capture()
            || self.delivery.modal()
            || self.delivery.busy
        {
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.request_native_source(ctx, id, true);
            return;
        }
        let state = &mut self.presentation;
        let mut source = match state.sources.get(id) {
            Some(Ok(source)) => source.clone(),
            Some(Err(_)) => {
                state.thumbnails.insert(id.to_owned(), None);
                return;
            }
            None => {
                self.fetch_render_scene(ctx, id);
                return;
            }
        };
        source.update_display(self.viewport.display);
        state.rendering_thumbnail = true;
        self.render_thumbnail(ctx, id, source);
    }

    fn render_thumbnail(&mut self, ctx: &Context, id: &str, source: CaptureSource) {
        let state = &mut self.presentation;
        let sender = state.media.0.clone();
        let generation = state.generation;
        let id = id.to_owned();
        let ctx = ctx.clone();
        self.viewport.capture_target().render(
            &source,
            THUMBNAIL_SIZE,
            THUMBNAIL_SIZE,
            false,
            move |result| {
                if sender
                    .send((generation, Media::Thumbnail(id, result)))
                    .is_ok()
                {
                    ctx.request_repaint();
                }
            },
        );
    }
}

fn scene_button(ui: &mut Ui, id: &str, name: &str, size: Vec2, active: bool) -> egui::Response {
    let response = ui
        .push_id(id, |ui| {
            ui.add(egui::Button::new("").min_size(size).frame(false))
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, name)
    });
    let background = if ui.layout().main_dir.is_horizontal() {
        chrome::horizontal_control_background(&response, response.rect, active)
    } else {
        chrome::control_background(&response, response.rect, active)
    };
    ui.painter().add(background);
    response.on_hover_text(name)
}

fn playback_button(ui: &mut Ui, label: &str, index: usize, playing: bool, enabled: bool) -> bool {
    let button = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .min_size(Vec2::new(54.0, 39.0))
            .frame(false),
    );
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    if button.hovered() || button.has_focus() {
        ui.painter().rect_filled(button.rect, 0, chrome::colors(ui).line);
    }
    let ink = if enabled { chrome::colors(ui).ink } else { chrome::colors(ui).muted };
    let c = button.rect.center();
    let stroke = Stroke::new(1.35_f32, ink);
    let p = |x, y| c + egui::vec2(x, y);
    if index == 1 && playing {
        for x in [-3.5, 3.5] {
            ui.painter()
                .line_segment([p(x, -8.0), p(x, 8.0)], Stroke::new(2.5_f32, ink));
        }
    } else {
        let sign = if index == 0 { -1.0 } else { 1.0 };
        let points = vec![
            p(-6.0 * sign, -8.0),
            p(7.0 * sign, 0.0),
            p(-6.0 * sign, 8.0),
        ];
        let fill = if index == 1 {
            ink
        } else {
            egui::Color32::TRANSPARENT
        };
        ui.painter()
            .add(egui::Shape::convex_polygon(points, fill, stroke));
        if index != 1 {
            ui.painter()
                .line_segment([p(10.0 * sign, -8.0), p(10.0 * sign, 8.0)], stroke);
        }
    }
    button.on_hover_text(label).clicked()
}
