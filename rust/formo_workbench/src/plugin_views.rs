// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the active model pane may supply transient fields. Sample at most
//! once per interval and keep a single bounded guest delivery in flight.
use super::{
    Arc, Cancellation, Context, Entry, Failure, INTERVAL, Instant, Receiver, SyncSender,
    TryRecvError, Value, json, mpsc, plugins, stopped,
};
use crate::viewport::ObservedFrame;
use formo_plugin_host::view::{
    ActiveTool, Cursor, Fields, MAX_SELECTION, Scene, Selection, Topic, ViewFilter, ViewKey,
    ViewNotice,
};
use std::sync::atomic::{AtomicU64, Ordering};

/// The URL remains in the desktop process. Never send it as a session id.
pub(super) struct Binding {
    document: String,
    url: String,
    session: u64,
}
impl Binding {
    pub(super) fn new(document: &str, url: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            document: document.to_owned(),
            url: url.to_owned(),
            session: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }
    pub(super) fn key(&self, head: &str) -> formo_plugin_host::lifecycle::DocumentKey {
        formo_plugin_host::lifecycle::DocumentKey {
            document: self.document.clone(),
            session: self.session,
            revision: head.into(),
        }
    }
    pub(super) fn matches(&self, document: &str, url: &str) -> bool {
        self.document == document && self.url == url
    }
}

pub(super) struct Source<'a> {
    pub frame: ObservedFrame,
    pub selected: &'a [String],
    pub tool: &'a str,
    pub plugin: Option<&'a str>,
    pub scene: Option<&'a str>,
}

fn pointer(ctx: &Context, frame: &ObservedFrame) -> Cursor {
    let layout = frame.camera.layout;
    let (pos, down) = ctx.input(|i| {
        (
            i.pointer.hover_pos().filter(|_| i.focused),
            i.pointer.primary_down(),
        )
    });
    let point = pos
        .filter(|&p| {
            ctx.layer_id_at(p)
                .is_some_and(|layer| layer.order == eframe::egui::Order::Background)
        })
        .map(|p| layout.physical([p.x.into(), p.y.into()]))
        .filter(|&p| layout.visible().is_some_and(|rect| rect.contains(p)));
    Cursor {
        point,
        primary: point.is_some() && down,
    }
}

impl Source<'_> {
    fn sample(&self, ctx: &Context, filter: &ViewFilter) -> Fields {
        let mut fields = Fields::default();
        for topic in &filter.topics {
            match topic {
                Topic::Selection => {
                    fields.selection = Some(Selection {
                        count: self.selected.len(),
                        ids: self
                            .selected
                            .iter()
                            .take(MAX_SELECTION)
                            .take_while(|id| {
                                !id.is_empty()
                                    && id.len() <= 256
                                    && !id.chars().any(char::is_control)
                            })
                            .cloned()
                            .collect(),
                    })
                }
                Topic::Camera => fields.camera = Some(self.frame.camera),
                Topic::Tool => {
                    fields.tool = Some(ActiveTool {
                        label: self.tool.into(),
                        plugin: self.plugin.map(Into::into),
                    })
                }
                Topic::Scene => {
                    fields.scene = Some(Scene {
                        active: self.scene.map(Into::into),
                    })
                }
                Topic::Environment => fields.environment = Some(self.frame.environment),
                Topic::Pointer => fields.pointer = Some(pointer(ctx, &self.frame)),
            }
        }
        fields
    }
}

#[derive(PartialEq)]
struct Sample {
    key: ViewKey,
    fields: Fields,
}

enum Message {
    Ready(Cancellation),
    Done(Option<ViewNotice>),
}

pub(super) struct Watch {
    pub name: String,
    filter: ViewFilter,
    send: SyncSender<(Arc<Sample>, bool)>,
    receive: Receiver<Result<Message, Failure>>,
    ready: Option<Cancellation>,
    pending: Option<Arc<Sample>>,
    latest: Option<Arc<Sample>>,
    earliest: Instant,
    resync: bool,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(stop) = &self.ready {
            stop.cancel();
        }
    }
}

impl Watch {
    pub(super) fn spawn(
        ctx: &Context,
        name: String,
        binding: &Binding,
        filter: ViewFilter,
        slot: Arc<()>,
    ) -> Result<Self, Failure> {
        let (send, work) = mpsc::sync_channel(1);
        let (tx, receive) = mpsc::sync_channel(1);
        let watch = Self {
            name: name.clone(),
            filter: filter.clone(),
            send,
            receive,
            ready: None,
            pending: None,
            latest: None,
            earliest: Instant::now(),
            resync: true,
        };
        let (ctx, doc, session) = (ctx.clone(), binding.document.clone(), binding.session);
        std::thread::Builder::new()
            .name("view-observer".into())
            .spawn(move || {
                let _slot = slot;
                let publish = |message| {
                    tx.send(message).map_err(|_| stopped())?;
                    ctx.request_repaint();
                    Ok::<_, Failure>(())
                };
                let run = || {
                    // Only the local console may opt in. A guest cannot add
                    // topics or reactivate an old grant by returning an object.
                    let granted = filter.topics.clone();
                    let mut sub = plugins::registry()?.0.subscribe_view(
                        Entry::Workbench,
                        &name,
                        &doc,
                        session,
                        filter,
                        &granted,
                    )?;
                    publish(Ok(Message::Ready(sub.cancellation())))?;
                    while let Ok((sample, resync)) = work.recv() {
                        if !plugins::available(&name, false, &[]) {
                            return Err(stopped());
                        }
                        let notice =
                            sub.poll(sample.key.clone(), sample.fields.clone(), &granted, resync)?;
                        publish(Ok(Message::Done(notice)))?;
                    }
                    Ok::<_, Failure>(())
                };
                if let Err(e) = run() {
                    let _ = publish(Err(e));
                }
            })
            .map_err(|_| stopped())?;
        Ok(watch)
    }

    pub(super) fn status(&self) -> Value {
        json!({"name":self.name,"view":self.filter,"pending":self.pending.is_some()||self.latest.is_none()})
    }

    pub(super) fn tick(
        &mut self,
        ctx: &Context,
        binding: &Binding,
        head: &str,
        source: Option<&Source<'_>>,
    ) -> Result<Option<Value>, Failure> {
        let message = match self.receive.try_recv() {
            Ok(result) => Some(result?),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => return Err(stopped()),
        };
        let done = match message {
            Some(Message::Ready(stop)) => {
                self.ready = Some(stop);
                None
            }
            Some(Message::Done(value)) => Some((self.pending.take().ok_or_else(stopped)?, value)),
            None => None,
        };
        if self.ready.is_none() {
            return Ok(None);
        }
        if !plugins::available(&self.name, false, &[]) {
            return Err(stopped());
        }
        let Some(src) = source else {
            // A hidden or replaced pane must never publish its old output.
            self.latest = None;
            self.resync = true;
            return Ok(None);
        };
        if self.pending.is_some() {
            return Ok(None);
        }
        let now = Instant::now();
        if done.is_none() && now < self.earliest {
            ctx.request_repaint_after(self.earliest - now);
            return Ok(None);
        }
        let current = Sample {
            key: src.frame.key(&binding.document, binding.session, head),
            fields: src.sample(ctx, &self.filter),
        };
        if let Some((sent, notice)) = done {
            if !self.resync && *sent == current {
                self.latest = Some(sent);
                return Ok(notice.map(|n| {
                    json!({"observer":self.name,"key":n.key,"sequence":n.sequence,
                    "snapshot":n.snapshot,"changed":n.changed,"output":n.output})
                }));
            }
            // An invisible or superseded delivery advances the guest's
            // baseline. Require a full visible snapshot before deltas resume.
            self.resync = true;
        }
        if !self.resync
            && self.latest.as_deref().is_some_and(|prev| {
                prev.key.viewport == current.key.viewport && prev.fields == current.fields
            })
        {
            return Ok(None);
        }
        if now < self.earliest {
            ctx.request_repaint_after(self.earliest - now);
            return Ok(None);
        }
        let sample = Arc::new(current);
        self.send
            .try_send((sample.clone(), self.resync))
            .map_err(|_| stopped())?;
        self.pending = Some(sample);
        self.resync = false;
        self.earliest = now + INTERVAL;
        Ok(None)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::Watches;
    use super::*;
    use crate::viewport::{Viewport, ViewportTool};
    use eframe::egui;
    use plugins::live_tests::desktop_session;
    use std::time::Duration;

    const NAME: &str = "formo.info.view";
    fn canvas() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(13., 55.), egui::vec2(800., 600.))
    }

    fn draw(ctx: &Context, view: &mut Viewport, inside: bool) -> ObservedFrame {
        let p = if inside {
            canvas().center()
        } else {
            egui::pos2(0., 0.)
        };
        let mut raw = egui::RawInput {
            screen_rect: Some(canvas()),
            focused: true,
            events: vec![egui::Event::PointerMoved(p)],
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(1.5);
        let mut result = None;
        let _ = ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::new())
                .show(ctx, |ui| {
                    view.show_pane(
                        ui,
                        &[],
                        ViewportTool::Select,
                        false,
                        false,
                        &mut None,
                        false,
                    );
                    result = view.current_frame(ctx.cumulative_pass_nr());
                });
        });
        assert!(view.current_frame(ctx.cumulative_pass_nr()).is_none());
        result.unwrap()
    }

    /// Keep a real model query outside the image path while two offline
    /// producers successively occupy the same viewport.
    pub(in crate::app::python_console::events) fn with_images(
        ctx: &Context,
        document: &str,
        head: &str,
        check: impl Fn(),
    ) {
        use formo_api::viewport::*;
        use formo_plugin_host::{
            presentation::{ImageLease, ImageRole, Reason},
            stream::{self, Current, Quality, StreamFrame, ViewStream, offline_capabilities},
        };
        let mut pane = Viewport::empty_in(0, canvas());
        let frame = draw(ctx, &mut pane, true);
        let view = ViewState {
            key: frame.key(document, 91, head),
            scene: SceneVersions::default(),
            camera: frame.camera,
        };
        let mut late: Option<StreamFrame> = None;
        let mut previous = None;
        for (i, producer) in ["offline.a", "offline.b"].into_iter().enumerate() {
            let current = Current {
                view: &view,
                producer,
                variant: 0,
                grant: i as u64 + 1,
                read_scene: true,
                present: true,
                max_dimension: 4096,
                max_bytes: 1 << 20,
                quality: Quality::Progressive,
            };
            let mut live =
                ViewStream::begin(&offline_capabilities(4096, 1 << 20), &current).unwrap();
            let work = live.take_latest(&current, None).unwrap().unwrap();
            let plan = work.plan();
            let image = ImageBuffer {
                handle: ImageHandle {
                    slot: 1,
                    generation: current.grant,
                },
                dimensions: [64, 48],
                stride_bytes: 192,
                format: PixelFormat::Rgb8,
                color_space: ColorSpace::Srgb,
                alpha: Alpha::Opaque,
            };
            let result = StreamFrame {
                version: stream::VERSION,
                stream: plan.stream,
                image: ImageResult {
                    version: VERSION,
                    id: plan.snapshot.id.clone(),
                    key: view.key.clone(),
                    sequence: plan.first_sequence,
                    progress: 0.2,
                    complete: false,
                    image,
                    region: ImageRegion {
                        origin: [0; 2],
                        size: image.dimensions,
                        source: Rect::UNIT,
                    },
                },
            };
            let pixels = Arc::new(vec![i as u8; image.required_bytes().unwrap() as usize]);
            let allocate = || ImageLease {
                key: view.key.clone(),
                request: plan.snapshot.id.clone(),
                role: ImageRole::Output,
                image,
                allocation_bytes: pixels.len() as u64,
                resource: pixels.clone(),
            };
            if let Some(old) = late.take() {
                assert_eq!(live.receive(&current, old, allocate()), Err(Reason::Stale));
                assert!(live.visible(&current).unwrap().is_none());
            }
            live.receive(&current, result.clone(), allocate()).unwrap();
            let shown = live.visible(&current).unwrap().unwrap();
            assert_eq!(shown.resource[0], i as u8);
            check();
            live.close();
            assert!(work.cancelled());
            assert_eq!(Arc::strong_count(&pixels), 1);
            late = Some(result);
            if let Some(old) = previous {
                assert_ne!(old, live.id())
            }
            previous = Some(live.id());
        }
    }

    #[test]
    fn sampled_fields_use_actual_dpi_clip_and_display() {
        let ctx = Context::default();
        let mut pane = Viewport::empty_in(0, canvas());
        let frame = draw(&ctx, &mut pane, true);
        let expected = frame.camera.layout.physical([413., 355.]);
        assert_eq!(pointer(&ctx, &frame).point, Some(expected));
        pane.display.grid = false;
        let other = draw(&ctx, &mut pane, false);
        assert!(!other.environment.grid);
        assert!(pointer(&ctx, &other).point.is_none());
        let selected = (0..200).map(|i| i.to_string()).collect::<Vec<_>>();
        let mut source = Source {
            frame,
            selected: &selected,
            tool: "Select",
            plugin: None,
            scene: None,
        };
        let filter = ViewFilter {
            version: 1,
            topics: vec![Topic::Selection],
        };
        let sample = source.sample(&ctx, &filter);
        assert!(sample.valid_for(&filter));
        assert_eq!(sample.selection.as_ref().unwrap().ids.len(), MAX_SELECTION);
        assert_eq!(sample.selection.unwrap().count, 200);
        let ids = ["first".into(), "\n".into(), "last".into()];
        source.selected = &ids;
        assert_eq!(
            source.sample(&ctx, &filter).selection.unwrap().ids,
            ["first"]
        );
    }

    #[test]
    #[ignore = "test_formo_model_observers supplies a temporary loopback document"]
    fn live_view_observer() {
        let (base, endpoint, call) = desktop_session();
        let query = json!({"version":1,"action":"query","steps":[]});
        let before = call(query.clone(), &base);
        let doc = before["document_id"].as_str().unwrap();
        let url = endpoint.key().to_owned();
        let ctx = Context::default();
        let mut watches = Watches::default();
        let announced = call(json!({"plugin":"list"}), &base);
        assert_eq!(announced["view_observers"][0]["name"], NAME);
        assert!(
            !announced["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == NAME)
        );
        let mut pane = Viewport::empty_in(0, canvas());
        let mut src = Source {
            frame: draw(&ctx, &mut pane, true),
            selected: &[],
            tool: "Select",
            plugin: None,
            scene: None,
        };
        let control = |w: &mut Watches, body: Value| {
            let value = super::super::super::model_input(&body.to_string(), Some(&base)).unwrap();
            w.control(&ctx, value, doc, &endpoint, &base).unwrap()
        };
        let start = json!({"observer":NAME,"view":{"version":1,"topics":["camera","selection","tool","pointer","scene","environment"]}});
        let wait = |w: &mut Watches, src: &Source<'_>| {
            let mut lines = vec![];
            let begin = Instant::now();
            loop {
                w.tick_views(&ctx, doc, &url, &base, Some(src), &mut lines);
                if let Some(line) = lines.pop() {
                    let event = serde_json::from_str::<Value>(&line).unwrap();
                    if event.get("error").is_some() {
                        assert_eq!(event, json!({"observer":NAME,"error":"cancelled"}));
                    } else {
                        assert_eq!(event["key"]["document"], doc);
                        assert!(event["key"]["session"].is_u64());
                    }
                    if let plugins::Endpoint::Service(address) = &endpoint {
                        assert!(!line.contains(address));
                    }
                    return event;
                }
                assert!(begin.elapsed() < Duration::from_secs(10), "no notification");
                std::thread::sleep(Duration::from_millis(3));
            }
        };
        control(&mut watches, start.clone());
        let initial = wait(&mut watches, &src);
        assert_eq!(initial["snapshot"], true);
        assert_eq!(initial["output"]["inside"], true);
        assert_eq!(initial["output"]["selected"], 0);
        assert_eq!(initial["sequence"], 1);
        assert_eq!(initial["key"]["revision"], base);
        assert_eq!(initial["key"]["document"], doc);
        let mut lines = vec![];
        let ids = vec!["x".to_string(), "y".to_string()];
        src.selected = &ids;
        src.plugin = Some("formo.tool.wall");
        // Hold the worker result until a more recent view is displayed.
        watches.views[0].earliest = Instant::now();
        watches.tick_views(&ctx, doc, &url, &base, Some(&src), &mut lines);
        assert!(watches.views[0].pending.is_some());
        pane.display.grid = false;
        let mut pose = pane.camera_pose();
        pose.distance *= 0.72;
        pane.apply_pose(&pose);
        src.frame = draw(&ctx, &mut pane, false);
        src.scene = Some("scene");
        assert!(lines.is_empty());
        let latest = wait(&mut watches, &src);
        assert_eq!(latest["snapshot"], true);
        assert_eq!(latest["sequence"], 3);
        assert_eq!(latest["output"]["inside"], false);
        assert_eq!(latest["output"]["grid"], false);
        assert_eq!(latest["output"]["selected"], 2);
        assert_eq!(latest["output"]["tool"], "formo.tool.wall");
        assert_eq!(latest["output"]["scene_selected"], true);
        assert_eq!(latest["key"]["session"], initial["key"]["session"]);
        assert_ne!(
            latest["key"]["view_version"],
            initial["key"]["view_version"]
        );
        for _ in 0..128 {
            watches.tick_views(&ctx, doc, &url, &base, Some(&src), &mut lines);
        }
        assert!(lines.is_empty() && watches.views[0].pending.is_none());
        src.selected = &[];
        let delta = wait(&mut watches, &src);
        assert_eq!(delta["snapshot"], false);
        assert_eq!(delta["changed"], json!(["selection"]));
        watches.tick_views(&ctx, doc, &url, &base, None, &mut lines);
        assert!(lines.is_empty());
        assert_eq!(wait(&mut watches, &src)["snapshot"], true);
        let mut second = Viewport::empty_in(1, canvas());
        src.frame = draw(&ctx, &mut second, true);
        assert_eq!(wait(&mut watches, &src)["snapshot"], true);
        assert_eq!(
            control(&mut watches, json!({"observer":"list"}))["observers"][0]["view"],
            start["view"]
        );
        control(&mut watches, json!({"observer":"cancel","name":NAME}));
        assert!(watches.views.is_empty());
        control(&mut watches, start.clone());
        watches.tick_views(&ctx, doc, "replaced", &base, Some(&src), &mut lines);
        assert!(watches.views.is_empty() && lines.is_empty());
        control(&mut watches, start);
        assert_ne!(
            wait(&mut watches, &src)["key"]["session"],
            initial["key"]["session"]
        );
        call(json!({"plugin":"unload","id":"formo.info"}), &base);
        assert_eq!(wait(&mut watches, &src)["error"], "cancelled");
        assert!(watches.views.is_empty());
        assert_eq!(call(query, &base), before);
    }
}
