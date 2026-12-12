use eframe::egui::Context;

use super::Workbench;

#[cfg(target_arch = "wasm32")]
impl super::Delivery {
    pub(super) fn video_active(&self) -> bool {
        false
    }
}

#[cfg(target_arch = "wasm32")]
impl Workbench {
    pub(in crate::app) fn check_video(&mut self, _ctx: &Context) {}
    pub(super) fn video_progress(&mut self, _ctx: &Context) {}
    pub(super) fn start_video_export(
        &mut self,
        _ctx: &Context,
        _name: String,
        _size: [u32; 2],
        _fps: u32,
    ) {
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use super::super::{Delivery, DeliveryEvent, ExportKind, decode};
    use super::{Context, Workbench};
    use crate::{
        api::{self, AnimationFrame, AnimationPlan, Request, SavedRender},
        chrome,
        viewport::{CaptureSource, DisplayOptions},
    };
    use eframe::egui;
    use serde_json::json;
    use std::collections::HashMap;

    pub(in crate::app::delivery) enum VideoEvent {
        Capability(Option<bool>),
        Step(u64, Result<VideoStep, String>),
    }

    pub(in crate::app::delivery) enum VideoStep {
        Plan(AnimationPlan),
        Started,
        Source(String, SavedRender),
        Frame,
        Finished(Vec<u8>),
    }

    pub(in crate::app::delivery) struct VideoExport {
        id: u64,
        base: String,
        name: String,
        size: [u32; 2],
        fps: u32,
        display: DisplayOptions,
        frames: Vec<AnimationFrame>,
        sources: HashMap<String, CaptureSource>,
        next: usize,
        started: bool,
        finishing: bool,
    }

    impl VideoExport {
        fn url(&self, op: &str) -> String {
            format!("{}/{op}", self.base)
        }
    }

    impl Delivery {
        pub(in crate::app::delivery) fn video_active(&self) -> bool {
            self.video.is_some()
        }

        fn video_send(
            &self,
            ctx: &Context,
            id: u64,
        ) -> impl FnOnce(Result<VideoStep, String>) + Send + 'static {
            let send = self.send(ctx);
            move |result| send(DeliveryEvent::Video(VideoEvent::Step(id, result)))
        }
    }

    impl Workbench {
        pub(in crate::app) fn check_video(&mut self, ctx: &Context) {
            if self.delivery.video_probe_sent {
                return;
            }
            let Some(url) = self.session_url("video-capability") else {
                return;
            };
            self.delivery.video_probe_sent = true;
            let send = self.delivery.send(ctx);
            api::fetch(Request::get(url), move |reply| {
                let available = reply
                    .and_then(decode::<serde_json::Value>)
                    .ok()
                    .and_then(|body| body["available"].as_bool());
                send(DeliveryEvent::Video(VideoEvent::Capability(available)));
            });
        }

        pub(in crate::app::delivery) fn start_video_export(
            &mut self,
            ctx: &Context,
            name: String,
            size: [u32; 2],
            fps: u32,
        ) {
            let Some(base) = self
                .session_url("")
                .map(|url| url.trim_end_matches('/').to_owned())
            else {
                self.delivery.busy = false;
                return;
            };
            let id = self.delivery.ticket();
            let video = VideoExport {
                id,
                base,
                name,
                size,
                fps,
                display: self.viewport.display,
                frames: Vec::new(),
                sources: HashMap::new(),
                next: 0,
                started: false,
                finishing: false,
            };
            let send = self.delivery.video_send(ctx, id);
            api::fetch(
                api::json_request(video.url("animation-plan"), json!({"fps":fps})),
                move |reply| {
                    send(reply.and_then(decode).map(VideoStep::Plan));
                },
            );
            self.delivery.video = Some(video);
        }

        pub(in crate::app::delivery) fn video_received(
            &mut self,
            ctx: &Context,
            event: VideoEvent,
        ) {
            let (id, result) = match event {
                VideoEvent::Capability(available) => {
                    self.delivery.video_probe_sent = available.is_some();
                    self.delivery.video_available = available.unwrap_or(false);
                    return;
                }
                VideoEvent::Step(id, result) => (id, result),
            };
            if !self
                .delivery
                .video
                .as_ref()
                .is_some_and(|video| video.id == id)
            {
                return;
            }
            let mut video = self.delivery.video.take().expect("Current video job");
            let step = match result {
                Ok(step) => step,
                Err(error) => {
                    self.cancel_video(video);
                    self.error = Some(error);
                    return;
                }
            };
            match step {
                VideoStep::Plan(plan) => {
                    if plan.frames.is_empty() || plan.fps != video.fps {
                        self.cancel_video(video);
                        self.error = Some(
                            self.t("No frames to export.", "没有可导出的帧。")
                                .to_owned(),
                        );
                        return;
                    }
                    video.frames = plan.frames;
                    let [width, height] = video.size;
                    let send = self.delivery.video_send(ctx, id);
                    api::fetch(
                        api::json_request(
                            video.url("video-start"),
                            json!({"width":width,"height":height,"fps":video.fps,"frames":video.frames.len()}),
                        ),
                        move |reply| send(reply.map(|_| VideoStep::Started)),
                    );
                }
                VideoStep::Started => {
                    video.started = true;
                    self.render_video_step(ctx, &mut video);
                }
                VideoStep::Source(view, source) => {
                    video.sources.insert(
                        view,
                        CaptureSource::saved(source.mesh, source.camera, video.display),
                    );
                    self.render_video_step(ctx, &mut video);
                }
                VideoStep::Frame => {
                    video.next += 1;
                    self.render_video_step(ctx, &mut video);
                }
                VideoStep::Finished(bytes) => {
                    self.save_delivery_result(ctx, ExportKind::Video.file(), video.name, Ok(bytes));
                    return;
                }
            }
            self.delivery.video = Some(video);
        }

        fn render_video_step(&mut self, ctx: &Context, video: &mut VideoExport) {
            let send = self.delivery.video_send(ctx, video.id);
            let Some(frame) = video.frames.get(video.next) else {
                self.viewport.clear_capture_scene();
                video.finishing = true;
                api::fetch(
                    api::json_request(video.url("video-finish"), json!({})),
                    move |reply| {
                        send(reply.map(VideoStep::Finished));
                    },
                );
                return;
            };
            let Some(mut source) = video.sources.get(&frame.view).cloned() else {
                let view = frame.view.clone();
                let url = video.url(&format!("render-scene?view={}", urlencoding::encode(&view)));
                api::fetch(Request::get(url), move |reply| {
                    send(
                        reply
                            .and_then(decode)
                            .map(|source| VideoStep::Source(view, source)),
                    );
                });
                return;
            };
            source.pose = frame.camera;
            let size = video.size;
            let url = video.url("video-frame");
            self.viewport
                .capture_target()
                .render(&source, size, size, false, move |result| {
                    match result.and_then(|frame| frame.png()) {
                        Ok(bytes) => {
                            api::fetch(Request::with_bytes(url, "image/png", bytes), move |reply| {
                                send(reply.map(|_| VideoStep::Frame));
                            })
                        }
                        Err(error) => send(Err(error)),
                    }
                });
        }

        fn cancel_video(&mut self, video: VideoExport) {
            self.delivery.busy = false;
            self.viewport.clear_capture_scene();
            if video.started {
                api::fetch(
                    api::json_request(video.url("video-cancel"), json!({})),
                    |_| {},
                );
            }
        }

        pub(in crate::app::delivery) fn video_progress(&mut self, ctx: &Context) {
            let Some(video) = self.delivery.video.as_ref() else {
                return;
            };
            let mut cancel = false;
            chrome::modal(ctx, "video progress", |ui| {
                ui.set_width(chrome::dialog_width(ctx, 376.0));
                chrome::dialog_title(ui, self.t("Exporting Scene Video", "正在导出场景视频"));
                if video.frames.is_empty() || video.finishing {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if video.finishing {
                            self.t("Encoding video…", "正在编码视频…")
                        } else {
                            self.t("Preparing frames…", "正在准备画面…")
                        });
                    });
                } else {
                    ui.add(
                        egui::ProgressBar::new(video.next as f32 / video.frames.len() as f32)
                            .text(format!("{} / {}", video.next, video.frames.len())),
                    );
                }
                chrome::dialog_actions(ui, |ui| {
                    cancel = ui
                        .add_enabled(
                            video.started && !video.finishing,
                            chrome::dialog_secondary(self.t("Cancel", "取消")),
                        )
                        .clicked();
                });
            });
            if cancel && let Some(video) = self.delivery.video.take() {
                self.cancel_video(video);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use desktop::{VideoEvent, VideoExport};
