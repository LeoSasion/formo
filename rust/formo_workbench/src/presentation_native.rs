// SPDX-License-Identifier: GPL-3.0-or-later
//! Native playback borrows the host's saved views. Only the final tab arrival
//! can ask to recall a scene. A preview or presentation never writes a view.
use super::*;
use formo_core::camera_timeline::{self, Playback as Mode, TimelineError};

impl Workbench {
    pub(super) fn native_plan(&self, kind: &Playback) -> Result<AnimationPlan, String> {
        self.sample_plan(Some(kind), PREVIEW_FPS)
    }

    pub(in crate::app) fn native_export_plan(&self, fps: u32) -> Result<AnimationPlan, String> {
        self.sample_plan(None, fps)
    }

    fn sample_plan(&self, kind: Option<&Playback>, fps: u32) -> Result<AnimationPlan, String> {
        let missing = || {
            self.t("Choose a saved scene.", "请选择已保存的场景。")
                .to_owned()
        };
        let mut views: Vec<_> = self
            .views
            .iter()
            .filter_map(|v| Some((v.id.as_str(), v.camera?)))
            .collect();
        let mode = match kind {
            None => {
                // A finite export always starts at the first saved view.
                if views.is_empty() || views.len() != self.views.len() {
                    return Err(missing());
                }
                Mode::Preview
            }
            Some(Playback::Scene { id, source }) => {
                let last = *views
                    .iter()
                    .find(|(key, _)| *key == id)
                    .ok_or_else(missing)?;
                views = vec![(id.as_str(), source.pose), last];
                Mode::Jump
            }
            _ => {
                if views.is_empty() {
                    return Err(missing());
                }
                let screen = matches!(kind, Some(Playback::Presentation));
                let start = if screen {
                    self.presentation
                        .screen
                        .as_ref()
                        .and_then(|s| s.loading.as_ref().or(s.view.as_ref()))
                } else {
                    self.current_view.as_ref()
                };
                if let Some(id) = start {
                    let first = views
                        .iter()
                        .position(|(key, _)| *key == id)
                        .ok_or_else(missing)?;
                    views.rotate_left(first);
                }
                if screen { Mode::Loop } else { Mode::Preview }
            }
        };
        let poses: Vec<_> = views.iter().map(|(_, p)| p.orbit()).collect();
        let samples = camera_timeline::frames(&poses, self.animation, mode, fps).map_err(|e| {
            match e {
                TimelineError::TooLong => self.t(
                    "Shorten the animation to 36,000 frames or fewer.",
                    "请将场景动画缩短到 36,000 帧以内。",
                ),
                _ => self.t(
                    "Check scene cameras and playback times.",
                    "请检查场景相机和播放时长。",
                ),
            }
            .to_owned()
        })?;
        Ok(AnimationPlan {
            fps,
            frames: samples
                .into_iter()
                .map(|sample| {
                    let (id, pose) = views[sample.owner];
                    api::AnimationFrame {
                        view: id.into(),
                        camera: pose.with_orbit(sample.orbit),
                    }
                })
                .collect(),
        })
    }

    pub(super) fn request_native_source(&mut self, ctx: &Context, id: &str, thumbnail: bool) {
        let (Some(host), Some(session), Some(revision)) = (
            self.native.clone(),
            self.session.clone(),
            self.modeling.revision().map(str::to_owned),
        ) else {
            return;
        };
        let state = &mut self.presentation;
        if thumbnail {
            if self.busy || state.rendering_thumbnail {
                return;
            }
            state.rendering_thumbnail = true;
        } else {
            if state.sources.contains_key(id) || !state.loading.is_empty() {
                return;
            }
            state.loading.insert(id.to_owned());
        }
        let sender = state.media.0.clone();
        let generation = state.generation;
        let fallback = self.native_style();
        let site = self.site.latlon();
        let year = super::super::appearance::shadow_year();
        let display = self.viewport.display;
        let id = id.to_owned();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = host
                .saved_render(&session, &revision, &id, fallback, site, year)
                .map(|r| CaptureSource::saved(r.mesh, r.camera, display));
            let media = if thumbnail {
                Media::ThumbnailSource(id, result)
            } else {
                Media::PlaybackSource(id, result)
            };
            if sender.send((generation, media)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    // Resolve only the current and upcoming view. While the source for the
    // displayed sample loads, freeze its frame index instead of skipping it.
    pub(super) fn prepare_native_sample(&mut self, ctx: &Context) -> bool {
        let state = &mut self.presentation;
        let Some(run) = &mut state.run else {
            return false;
        };
        let Some(plan) = &run.plan else {
            return false;
        };
        if run.paused.is_some() {
            return false;
        }
        if matches!(run.kind, Playback::Scene { .. }) {
            return true;
        }
        let now = ctx.input(|i| i.time);
        let start = *run.started.get_or_insert(now);
        let frame = run
            .waiting
            .unwrap_or_else(|| frame_index(plan, &run.kind, now - start));
        let current = &plan.frames[frame].view;
        let next = plan.frames[frame + 1..]
            .iter()
            .find(|f| f.view != *current)
            .map(|f| &f.view);
        state
            .sources
            .retain(|key, _| key == current || Some(key) == next);
        match state.sources.get(current) {
            Some(Err(error)) => {
                let error = error.clone();
                self.animation_failed(ctx, error);
                return false;
            }
            None => {
                run.waiting = Some(frame);
                let id = current.clone();
                self.request_native_source(ctx, &id, false);
                return false;
            }
            Some(Ok(_)) => {}
        }
        if run.waiting.take().is_some() {
            run.started = Some(now - frame as f64 / f64::from(plan.fps));
        }
        if let Some(id) = next.cloned() {
            self.request_native_source(ctx, &id, false);
        }
        true
    }
}
