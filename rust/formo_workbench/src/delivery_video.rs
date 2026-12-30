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
    use super::super::ExportDialog;
    use super::super::{Delivery, DeliveryEvent, ExportKind, decode};
    use super::{Context, Workbench};
    use crate::viewport::CaptureFrame;
    use crate::{
        api::{self, AnimationFrame, AnimationPlan, Request, SavedRender},
        chrome,
        viewport::{CaptureSource, DisplayOptions},
    };
    use eframe::egui;
    use serde_json::json;
    use std::sync::mpsc::{SyncSender, sync_channel};
    use std::{collections::HashMap, path::PathBuf};

    pub(in crate::app::delivery) enum VideoEvent {
        Capability(Option<bool>),
        Step(u64, Result<VideoStep, String>),
    }

    pub(in crate::app::delivery) enum VideoStep {
        Folder(Option<PathBuf>),
        Prepared(tempfile::NamedTempFile),
        Plan(AnimationPlan),
        Started,
        Source(String, SavedRender),
        Frame,
        Finished(Vec<u8>),
    }

    struct Sequence {
        session: String,
        revision: String,
        transparent: bool,
        movie: bool,
        folder: PathBuf,
        writer: Option<SyncSender<CaptureFrame>>,
    }

    pub(in crate::app::delivery) struct VideoExport {
        sequence: Option<Sequence>,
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
        ) -> impl Fn(Result<VideoStep, String>) + Send + 'static {
            let send = self.send(ctx);
            move |result| send(DeliveryEvent::Video(VideoEvent::Step(id, result)))
        }
    }

    fn prepare_frame(folder: &std::path::Path, frame: CaptureFrame) -> Result<VideoStep, String> {
        use std::io::Write;
        let bytes = frame.png()?;
        let mut file = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.flush().map_err(|e| e.to_string())?;
        Ok(VideoStep::Prepared(file))
    }

    fn frame_name(stem: &str, frame: usize, count: usize) -> String {
        let width = count.to_string().len().max(4);
        format!("{stem}_{:0width$}.png", frame + 1)
    }

    fn valid_stem(stem: &str) -> bool {
        !stem.is_empty()
            && stem.len() <= 180
            && !stem.ends_with('.')
            && !stem
                .chars()
                .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
            && std::path::Path::new(stem)
                .file_name()
                .is_some_and(|s| s == stem)
    }

    #[test]
    fn scene_sequence_preserves_a_conflicting_frame_and_cancelled_output() {
        let parent = tempfile::tempdir().unwrap();
        let folder = parent.path().join("Plan");
        std::fs::create_dir(&folder).unwrap();
        let first = folder.join(frame_name("Plan", 0, 2));
        std::fs::write(&first, b"prior").unwrap();
        assert_eq!(
            std::fs::create_dir(&folder).unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        let frame = || CaptureFrame {
            size: [1, 1],
            rgba: vec![12, 13, 15, 255],
        };
        let VideoStep::Prepared(file) = prepare_frame(&folder, frame()).unwrap() else {
            unreachable!()
        };
        assert!(file.persist_noclobber(&first).is_err());
        assert_eq!(std::fs::read(&first).unwrap(), b"prior");
        drop(prepare_frame(&folder, frame()).unwrap());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn cancelled_or_conflicting_final_frame_never_reports_success() {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.session = Some("current".into());
        app.modeling.applied(Some("rev".into()), Some("doc".into()));
        for movie in [false, true] {
            for cancel in [false, true] {
                let folder = tempfile::tempdir().unwrap();
                let dest = folder.path().join(if movie { "Plan.mkv" } else { "Plan_0001.png" });
                let temp = tempfile::NamedTempFile::new_in(folder.path()).unwrap();
                let id = app.delivery.ticket();
                app.error = None;
                app.delivery.busy = true;
                app.delivery.video = Some(VideoExport {
                    id,
                    name: "Plan".into(),
                    base: String::new(),
                    size: [32, 32],
                    fps: 24,
                    display: app.viewport.display,
                    frames: vec![AnimationFrame {
                        view: "A".into(),
                        camera: app.viewport.camera_pose(),
                    }],
                    sources: HashMap::new(),
                    next: 0,
                    started: true,
                    finishing: false,
                    sequence: Some(Sequence {
                        movie,
                        folder: folder.path().into(),
                        session: "current".into(),
                        revision: "rev".into(),
                        transparent: false,
                        writer: None,
                    }),
                });
                app.delivery.video_send(&ctx, id)(Ok(VideoStep::Prepared(temp)));
                let mut input = egui::RawInput::default();
                if cancel {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: Some(egui::Key::Escape),
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                        repeat: false,
                    });
                } else {
                    std::fs::write(&dest, b"existing").unwrap();
                }
                let _ = ctx.run(input, |ctx| app.delivery_received(ctx));
                assert!(!app.delivery.busy && !app.delivery.video_active());
                assert!(app.delivery.notice.is_none());
                if cancel {
                    assert!(app.error.is_none());
                    assert_eq!(folder.path().read_dir().unwrap().count(), 0);
                } else {
                    assert!(app.error.is_some());
                    assert_eq!(std::fs::read(dest).unwrap(), b"existing");
                }
            }
        }
    }

    #[test]
    fn scene_sequence_stays_in_a_new_directory_with_padded_names() {
        for name in [
            "",
            ".",
            "..",
            "../images",
            "c:\\work",
            "a/b",
            "test.",
            "f:x",
        ] {
            assert!(!valid_stem(name));
        }
        assert!(valid_stem("外观 1"));
        assert_eq!(frame_name("外观 1", 0, 24), "外观 1_0001.png");
        assert_eq!(frame_name("Front", 23, 36000), "Front_00024.png");
    }

    impl Workbench {
        fn sequence_source(
            &self,
            session: &str,
            revision: &str,
            id: String,
            send: impl FnOnce(Result<SavedRender, String>) + Send + 'static,
        ) {
            let Some(host) = self.native.clone() else {
                send(Err(self.t("Document closed.", "文档已关闭。").into()));
                return;
            };
            let (session, revision) = (session.to_owned(), revision.to_owned());
            let style = self.native_style();
            let site = self.site.latlon();
            let year = crate::app::appearance::shadow_year();
            std::thread::spawn(move || {
                send(host.saved_render(&session, &revision, &id, style, site, year));
            });
        }

        pub(in crate::app::delivery) fn sequence_preview(&mut self, ctx: &Context) {
            let ticket = self.delivery.ticket();
            let send = self.delivery.send(ctx);
            let Some(dialog) = self.delivery.dialog.as_mut() else {
                return;
            };
            let Some((session, revision)) = dialog.binding.clone() else {
                return;
            };
            let Some(view) = self.views.first() else {
                return;
            };
            dialog.saved_id = Some(view.id.clone());
            dialog.source_ticket = ticket;
            let display = self.viewport.display;
            self.sequence_source(&session, &revision, view.id.clone(), move |r| {
                send(super::super::DeliveryEvent::Scene(
                    ticket,
                    r.map(|r| CaptureSource::saved(r.mesh, r.camera, display)),
                ));
            });
        }

        pub(in crate::app::delivery) fn start_sequence(
            &mut self,
            ctx: &Context,
            dialog: &ExportDialog,
        ) {
            self.delivery.busy = false;
            let name = dialog.name.trim();
            let name = if dialog.movie {
                name.strip_suffix(".mkv").unwrap_or(name)
            } else {
                name
            };
            if !valid_stem(name) {
                self.error = Some(
                    self.t("Choose a name without a path.", "请输入不含路径的名称。")
                        .into(),
                );
                return;
            }
            let Some((session, revision)) = dialog.binding.clone() else {
                return;
            };
            let plan = match self.native_export_plan(dialog.fps) {
                Ok(plan) => plan,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            };
            let id = self.delivery.ticket();
            let send = self.delivery.video_send(ctx, id);
            let mut sources = HashMap::new();
            if let (Some(view), Some(source)) = (&dialog.saved_id, &dialog.saved_source) {
                sources.insert(view.clone(), source.clone());
            }
            self.delivery.busy = true;
            self.delivery.video = Some(VideoExport {
                id,
                base: String::new(),
                name: name.to_owned(),
                size: dialog.options.size,
                fps: dialog.fps,
                display: self.viewport.display,
                frames: plan.frames,
                sources,
                next: 0,
                started: false,
                finishing: false,
                sequence: Some(Sequence {
                    session,
                    revision,
                    transparent: dialog.options.transparent && !dialog.movie,
                    movie: dialog.movie,
                    folder: PathBuf::new(),
                    writer: None,
                }),
            });
            #[cfg(feature = "qa-benchmark")]
            if let Some(parent) =
                ctx.data_mut(|d| d.remove_temp::<PathBuf>(egui::Id::new("qa-sequence-parent")))
            {
                send(Ok(VideoStep::Folder(Some(parent))));
                return;
            }
            let title = self
                .t("Choose the export folder", "选择导出位置")
                .to_string();
            std::thread::spawn(move || {
                let folder = api::system_file_dialog()
                    .and_then(|dialog| pollster::block_on(dialog.set_title(title).pick_folder()));
                send(Ok(VideoStep::Folder(folder.map(|f| f.path().to_owned()))));
            });
        }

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
                sequence: None,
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
            // Worker replies are polled before the progress dialog. Honor an
            // Escape in this frame before publishing a file or a new folder.
            if let Some(seq) = &video.sequence
                && (ctx.input(|i| i.key_pressed(egui::Key::Escape))
                    || self.session.as_ref() != Some(&seq.session)
                    || self.modeling.revision() != Some(seq.revision.as_str()))
            {
                self.cancel_video(video);
                return;
            }
            let step = match result {
                Ok(step) => step,
                Err(error) => {
                    self.cancel_video(video);
                    self.error = Some(error);
                    return;
                }
            };
            match step {
                VideoStep::Folder(parent) => {
                    let Some(parent) = parent else {
                        self.cancel_video(video);
                        return;
                    };
                    let seq = video.sequence.as_mut().expect("native frame folder");
                    seq.folder = if seq.movie {
                        parent
                    } else {
                        parent.join(&video.name)
                    };
                    if seq.movie && seq.folder.join(format!("{}.mkv", video.name)).exists() {
                        self.cancel_video(video);
                        self.error = Some(
                            self.t(
                                "File exists. Choose another name.",
                                "文件已存在，请换一个名称。",
                            )
                            .into(),
                        );
                        return;
                    }
                    if !seq.movie
                        && let Err(error) = std::fs::create_dir(&seq.folder)
                    {
                        self.cancel_video(video);
                        self.error = Some(format!(
                            "{} {error}",
                            self.t(
                                "Cannot create a new frame folder. Choose a different name.",
                                "无法创建新的序列文件夹，请换一个名称。"
                            )
                        ));
                        return;
                    }
                    // At most one frame is outstanding. Only the UI thread
                    // commits a completed file after rechecking the binding.
                    let (writer, input) = sync_channel(1);
                    seq.writer = Some(writer);
                    let folder = seq.folder.clone();
                    let send = self.delivery.video_send(ctx, id);
                    let (movie, size, fps, count) =
                        (seq.movie, video.size, video.fps, video.frames.len());
                    std::thread::spawn(move || {
                        if movie {
                            let encode = || -> std::io::Result<_> {
                                let file = tempfile::NamedTempFile::new_in(&folder)?;
                                let mut encoder =
                                    super::super::mkv::Movie::new(file, size, fps, count)?;
                                for i in 0..count {
                                    let Ok(frame) = input.recv() else {
                                        return Ok(None);
                                    };
                                    encoder.push(frame)?;
                                    if i + 1 < count {
                                        send(Ok(VideoStep::Frame));
                                    }
                                }
                                encoder.finish().map(Some)
                            };
                            match encode() {
                                Ok(Some(file)) => send(Ok(VideoStep::Prepared(file))),
                                Err(e) => send(Err(e.to_string())),
                                Ok(None) => {}
                            }
                            return;
                        }
                        while let Ok(frame) = input.recv() {
                            send(prepare_frame(&folder, frame));
                        }
                    });
                    video.started = true;
                    self.render_video_step(ctx, &mut video);
                }
                VideoStep::Prepared(temp) => {
                    let seq = video.sequence.as_ref().expect("native frame");
                    let dest = if seq.movie {
                        seq.folder.join(format!("{}.mkv", video.name))
                    } else {
                        seq.folder
                            .join(frame_name(&video.name, video.next, video.frames.len()))
                    };
                    if let Err(error) = temp.persist_noclobber(dest) {
                        self.cancel_video(video);
                        self.error = Some(error.error.to_string());
                        return;
                    }
                    video.next += 1;
                    if video.next == video.frames.len() {
                        self.viewport.clear_capture_scene();
                        self.delivery.busy = false;
                        self.delivery.notice = Some(format!(
                            "{} {} · {} {}",
                            self.t("Exported", "已导出"),
                            video.name,
                            video.next,
                            if seq.movie { "MKV" } else { "PNG" }
                        ));
                        return;
                    }
                    self.render_video_step(ctx, &mut video);
                }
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
                    if video.sequence.is_some() {
                        video.sources.clear();
                    }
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
                if let Some(seq) = &video.sequence {
                    self.sequence_source(&seq.session, &seq.revision, view.clone(), move |r| {
                        send(r.map(|source| VideoStep::Source(view, source)));
                    });
                    return;
                }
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
            if let Some(seq) = &video.sequence {
                if seq.transparent {
                    source.hide_construction_grid();
                }
                let writer = seq.writer.clone().expect("frame folder ready");
                self.viewport.capture_target().render(
                    &source,
                    size,
                    size,
                    seq.transparent,
                    move |result| {
                        if let Err(error) = result
                            .and_then(|frame| writer.try_send(frame).map_err(|e| e.to_string()))
                        {
                            send(Err(error));
                        }
                    },
                );
                return;
            }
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
            if video.started && video.sequence.is_none() {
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
                chrome::dialog_title(
                    ui,
                    if video.sequence.as_ref().is_some_and(|s| !s.movie) {
                        self.t("Exporting PNG Sequence", "正在导出 PNG 序列")
                    } else {
                        self.t("Exporting Scene Video", "正在导出场景视频")
                    },
                );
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
            cancel |= video.sequence.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape));
            if cancel && let Some(video) = self.delivery.video.take() {
                self.cancel_video(video);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) use desktop::{VideoEvent, VideoExport};
