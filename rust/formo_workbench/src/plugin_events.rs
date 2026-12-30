// SPDX-License-Identifier: GPL-3.0-or-later
//! Desktop observers consume committed model pages on a worker. The frame
//! loop supplies only the latest displayed head. It never queues each edit.
#[path = "plugin_lifecycle.rs"]
mod lifecycle;
#[path = "plugin_views.rs"]
mod views;
use super::{Context, Workbench, plugins};
use formo_api::{Failure, event_page_size};
use formo_plugin_host::lifecycle::{DocumentFilter, Phase};
use formo_plugin_host::view::ViewFilter;
use formo_plugin_host::{Cancellation, Entry, EventQuery, Notice};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};

const MAX_WATCHES: usize = 4;
const INTERVAL: Duration = Duration::from_millis(50);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    observer: String,
    base: String,
    name: Option<String>,
    since: Option<String>,
    limit: Option<usize>,
    filter: Option<Box<formo_api::EventFilter>>,
    view: Option<ViewFilter>,
    document: Option<DocumentFilter>,
}

fn invalid() -> Failure {
    Failure::new(
        "plugin_arguments",
        "Use an observer command or list/cancel on the displayed root document.",
    )
}

fn stopped() -> Failure {
    Failure::new("cancelled", "The subscription is no longer active.")
}

enum Message {
    Ready(Cancellation, bool),
    Page(Notice),
    // A concurrent commit won. Keep the cursor and wait for a newer head.
    Conflict,
}

struct Watch {
    name: String,
    document: String,
    url: String,
    next: String,
    requested: Option<String>,
    conflict: Option<String>,
    ready: Option<(Cancellation, bool)>,
    send: SyncSender<String>,
    receive: Receiver<Result<Message, Failure>>,
    earliest: Instant,
    initial: bool,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some((stop, _)) = &self.ready {
            stop.cancel();
        }
    }
}

impl Watch {
    fn spawn(
        ctx: &Context,
        name: String,
        doc: &str,
        endpoint: &plugins::Endpoint,
        query: EventQuery,
        slot: Arc<()>,
    ) -> Result<Self, Failure> {
        let (send, work) = mpsc::sync_channel::<String>(1);
        let (tx, receive) = mpsc::sync_channel(1);
        let watch = Self {
            name: name.clone(),
            document: doc.into(),
            url: endpoint.key().into(),
            next: query.since.clone(),
            requested: None,
            conflict: None,
            ready: None,
            send,
            receive,
            earliest: Instant::now(),
            initial: true,
        };
        let (ctx, doc, endpoint) = (ctx.clone(), doc.to_owned(), endpoint.clone());
        std::thread::Builder::new()
            .name("model-observer".into())
            .spawn(move || {
                let _slot = slot;
                let publish = |message| {
                    tx.send(message).map_err(|_| stopped())?;
                    ctx.request_repaint();
                    Ok::<_, Failure>(())
                };
                let run = || {
                    let (reg, write) = plugins::registry()?;
                    let mut sub = reg.subscribe(Entry::Workbench, &name, &doc, query)?;
                    publish(Ok(Message::Ready(sub.cancellation(), write)))?;
                    while let Ok(head) = work.recv() {
                        let read = plugins::available(&name, write, &[]);
                        match sub.poll(&doc, &head, read, |req| endpoint.observe(&name, req)) {
                            Ok(page) => publish(Ok(Message::Page(page)))?,
                            Err(e) if e.code == "conflict" => publish(Ok(Message::Conflict))?,
                            Err(e) => return Err(e),
                        }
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

    fn tick(
        &mut self,
        ctx: &Context,
        doc: &str,
        url: &str,
        head: &str,
    ) -> Result<Option<Value>, Failure> {
        if self.document != doc || self.url != url {
            return Err(stopped());
        }
        let message = match self.receive.try_recv() {
            Ok(value) => Some(value?),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => return Err(stopped()),
        };
        if let Some(Message::Ready(stop, write)) = message {
            self.ready = Some((stop, write));
            self.schedule(ctx, head)?;
            return Ok(None);
        }
        let Some((_, write)) = self.ready.as_ref() else {
            return Ok(None);
        };
        // Check again on the receiving side, even for a completed page.
        if !plugins::available(&self.name, *write, &[]) {
            return Err(stopped());
        }
        let mut output = None;
        match message {
            Some(Message::Conflict) => {
                self.conflict = self.requested.take();
            }
            Some(Message::Page(page)) => {
                self.requested = None;
                self.conflict = None;
                self.next = page.next;
                if page.notification.is_some() || self.initial {
                    let mut summary = json!({"observer":self.name,"next":self.next,
                        "more":page.more,"matched":page.matched});
                    if let Some(report) = page.notification {
                        // Bound the console backlog even for custom output.
                        if formo_api::json_byte_len(&report.data).is_ok_and(|n| n <= 16 * 1024) {
                            summary["plugin"] = json!(report);
                        } else {
                            summary["output_omitted"] = json!(true);
                        }
                    }
                    output = Some(summary);
                }
                self.initial = false;
            }
            _ => {}
        }
        self.schedule(ctx, head)?;
        Ok(output)
    }

    fn schedule(&mut self, ctx: &Context, head: &str) -> Result<(), Failure> {
        if self.requested.is_none()
            && self.conflict.as_deref() != Some(head)
            && (self.initial || head != self.next)
        {
            let now = Instant::now();
            if now < self.earliest {
                ctx.request_repaint_after(self.earliest - now);
            } else {
                self.send.try_send(head.to_owned()).map_err(|_| stopped())?;
                self.requested = Some(head.to_owned());
                self.earliest = now + INTERVAL;
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Watches {
    entries: Vec<Watch>,
    views: Vec<views::Watch>,
    documents: Vec<lifecycle::Watch>,
    binding: Option<views::Binding>,
    // A cancelled worker may still be awaiting a read. Reserve its slot
    // until it exits, so repeated cancel/start cannot spawn without bound.
    workers: Arc<()>,
}

impl Watches {
    pub(super) fn release(&mut self) {
        self.documents.clear();
        self.entries.clear();
        self.views.clear();
        self.binding = None;
    }

    fn control(
        &mut self,
        ctx: &Context,
        body: Value,
        doc: &str,
        endpoint: &plugins::Endpoint,
        head: &str,
    ) -> Result<Value, Failure> {
        let url = endpoint.key();
        let Control {
            observer,
            base,
            name,
            since,
            limit,
            filter,
            view,
            document,
        } = serde_json::from_value(body).map_err(|_| invalid())?;
        if base != head {
            return Err(Failure::new(
                "conflict",
                "Use the current displayed revision.",
            ));
        }
        let settings = since.is_some() || limit.is_some() || filter.is_some();
        if view.as_ref().is_some_and(|v| !v.valid() || settings) {
            return Err(invalid());
        }
        let settings = settings || view.is_some();
        if document.as_ref().is_some_and(|f| !f.valid() || settings) {
            return Err(invalid());
        }
        let settings = settings || document.is_some();
        match observer.as_str() {
            "list" if name.is_none() && !settings => {
                let entries: Vec<_> = self
                    .entries
                    .iter()
                    .map(|w| {
                        json!({"name":w.name,
                    "next":w.next,"pending":w.initial||w.requested.is_some()})
                    })
                    .chain(self.views.iter().map(views::Watch::status))
                    .chain(self.documents.iter().map(lifecycle::Watch::status))
                    .collect();
                Ok(json!({"observers":entries}))
            }
            "cancel" if !settings => {
                let key = name.ok_or_else(invalid)?;
                if let Some(i) = self.documents.iter().position(|w| w.name == key) {
                    self.documents.remove(i);
                    return Ok(json!({"cancelled":key}));
                }
                if let Some(i) = self.views.iter().position(|w| w.name == key) {
                    self.views.remove(i);
                    return Ok(json!({"cancelled":key}));
                }
                let i = self
                    .entries
                    .iter()
                    .position(|w| w.name == key)
                    .ok_or_else(invalid)?;
                self.entries.remove(i);
                Ok(json!({"cancelled":key}))
            }
            "cancel" | "list" => Err(invalid()),
            _ => {
                if name.is_some()
                    || observer.is_empty()
                    || observer.len() > 256
                    || self.entries.iter().any(|w| w.name == observer)
                    || self.views.iter().any(|w| w.name == observer)
                    || self.documents.iter().any(|w| w.name == observer)
                {
                    return Err(invalid());
                }
                if Arc::strong_count(&self.workers) > MAX_WATCHES {
                    return Err(Failure::new(
                        "limit",
                        "At most four concurrent observer workers.",
                    ));
                }
                if view.is_some() || document.is_some() {
                    let binding = self
                        .binding
                        .get_or_insert_with(|| views::Binding::new(doc, url));
                    if !binding.matches(doc, url) {
                        return Err(stopped());
                    }
                    if let Some(filter) = view {
                        self.views.push(views::Watch::spawn(
                            ctx,
                            observer.clone(),
                            binding,
                            filter,
                            self.workers.clone(),
                        )?);
                    } else if let Some(filter) = document {
                        self.documents.push(lifecycle::Watch::spawn(
                            ctx,
                            observer.clone(),
                            binding.key(head),
                            filter,
                            self.workers.clone(),
                        )?);
                    }
                    return Ok(json!({"starting":observer}));
                }
                let query = EventQuery {
                    since: since.unwrap_or(base),
                    limit: limit.unwrap_or_else(event_page_size),
                    filter,
                };
                self.entries.push(Watch::spawn(
                    ctx,
                    observer.clone(),
                    doc,
                    endpoint,
                    query,
                    self.workers.clone(),
                )?);
                Ok(json!({"starting":observer}))
            }
        }
    }

    // Disconnect the old owner before any successor sees an update. The
    // returned receivers belong only to it. The frame loop never awaits them.
    fn finish(
        &mut self,
        doc: &str,
        url: &str,
        head: &str,
        phase: Phase,
    ) -> Vec<lifecycle::Receipt> {
        let mut receipts = Vec::new();
        if let Some(binding) = self.binding.as_ref().filter(|b| b.matches(doc, url)) {
            let key = binding.key(head);
            for watch in self.documents.drain(..) {
                if let Some(end) = watch.finish(&key, phase) {
                    receipts.push(end);
                }
            }
        }
        self.release();
        receipts
    }

    fn tick_views(
        &mut self,
        ctx: &Context,
        doc: &str,
        url: &str,
        head: &str,
        src: Option<&views::Source<'_>>,
        lines: &mut Vec<String>,
    ) {
        let Some(binding) = &self.binding else { return };
        if !binding.matches(doc, url) {
            self.release();
            return;
        }
        self.views.retain_mut(|watch| {
            match watch.tick(ctx, binding, head, src) {
                Ok(Some(data)) => lines.push(data.to_string()),
                Ok(None) => {}
                Err(e) => {
                    lines.push(json!({"observer":watch.name,"error":e.code}).to_string());
                    return false;
                }
            }
            true
        });
    }

    fn tick(&mut self, ctx: &Context, doc: &str, url: &str, head: &str, lines: &mut Vec<String>) {
        if !self.documents.is_empty() {
            let Some(binding) = self.binding.as_ref().filter(|b| b.matches(doc, url)) else {
                self.release();
                return;
            };
            let key = binding.key(head);
            self.documents.retain_mut(|watch| {
                match watch.tick(&key) {
                    Ok(Some(data)) => lines.push(data.to_string()),
                    Ok(None) => {}
                    Err(e) => {
                        lines.push(json!({"observer":watch.name,"error":e.code}).to_string());
                        return false;
                    }
                }
                true
            });
        }
        self.entries.retain_mut(|watch| {
            match watch.tick(ctx, doc, url, head) {
                Ok(Some(data)) => lines.push(data.to_string()),
                Ok(None) => {}
                Err(e) => {
                    lines.push(
                        json!({"observer":watch.name,"next":watch.next,"error":e.code}).to_string(),
                    );
                    return false;
                }
            }
            true
        });
    }
}

impl Workbench {
    pub(in crate::app) fn finish_plugin_observers(&mut self, phase: Phase) {
        let scope = self
            .model_endpoint()
            .zip(self.modeling.document_id())
            .zip(self.modeling.revision());
        let watches = &mut self.python_console.watches;
        if let Some(((endpoint, doc), head)) = scope {
            drop(watches.finish(doc, endpoint.key(), head, phase));
        } else {
            watches.release();
        }
    }

    pub(super) fn control_observer(&mut self, ctx: &Context, body: Value) {
        let run = || {
            if self.closing || !self.edit_path.is_empty() {
                return Err(invalid());
            }
            let endpoint = self.model_endpoint().ok_or_else(invalid)?;
            let doc = self.modeling.document_id().ok_or_else(invalid)?;
            let head = self.modeling.revision().ok_or_else(invalid)?;
            self.python_console
                .watches
                .control(ctx, body, doc, &endpoint, head)
        };
        let value = run().unwrap_or_else(|error| json!({"error":error}));
        self.python_console.current.push(value.to_string());
    }

    pub(in crate::app) fn poll_plugin_observers(&mut self, ctx: &Context) {
        if self.python_console.watches.entries.is_empty()
            && self.python_console.watches.views.is_empty()
            && self.python_console.watches.documents.is_empty()
        {
            return;
        }
        let scope = if self.closing || !self.edit_path.is_empty() {
            None
        } else {
            self.model_endpoint()
                .zip(self.modeling.document_id())
                .zip(self.modeling.revision())
        };
        let console = &mut self.python_console;
        let Some(((endpoint, doc), head)) = scope else {
            console.watches.release();
            return;
        };
        let buffer = if console.recipe {
            &mut console.current
        } else {
            &mut console.other
        };
        let previous = buffer.lines.len();
        if !console.watches.views.is_empty() {
            let src = self
                .viewport
                .current_frame(ctx.cumulative_pass_nr())
                .map(|frame| views::Source {
                    frame,
                    selected: &self.selected,
                    tool: self.tool.label(false),
                    plugin: console.tool.as_ref().map(|t| t.command()),
                    scene: self.current_view.as_deref(),
                });
            console.watches.tick_views(
                ctx,
                doc,
                endpoint.key(),
                head,
                src.as_ref(),
                &mut buffer.lines,
            );
        }
        console
            .watches
            .tick(ctx, doc, endpoint.key(), head, &mut buffer.lines);
        if previous != buffer.lines.len() {
            buffer.bound_output();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugins::live_tests::desktop_session;

    const OBSERVER: &str = "formo.info.activity";

    #[test]
    fn controls_fail_closed_before_loading_guest() {
        let mut watches = Watches::default();
        for input in [
            json!({"observer":"list","base":"stale"}),
            json!({"observer":"list","base":"r","filter":{}}),
            json!({"observer":"cancel","base":"r","name":"unknown"}),
            json!({"observer":"list","base":"r","view":{"version":1,"topics":["tool"]}}),
            json!({"observer":"v","base":"r","view":{"version":2,"topics":["tool"]}}),
            json!({"observer":"v","base":"r","view":{"version":1,"topics":["tool","tool"]}}),
            json!({"observer":"v","base":"r","view":{"version":1,"topics":["tool"]},"since":"r"}),
            json!({"observer":"v","base":"r","view":{"version":1,"topics":["camera"],"write":true}}),
            json!({"observer":"d","base":"r","document":{"version":1,"phases":[]}}),
            json!({"observer":"d","base":"r","document":{"version":1,"phases":["closed","closed"]}}),
            json!({"observer":"d","base":"r","document":{"version":1,"phases":["closed"],"url":"invalid"}}),
            json!({"observer":"d","base":"r","document":{"version":1,"phases":["attached"]},"limit":1}),
            json!({"observer":"d","base":"r","document":{"version":1,"phases":["closed"]},"view":{"version":1,"topics":["tool"]}}),
            json!({"observer":"list","base":"r","document":{"version":1,"phases":["closed"]}}),
            json!({"observer":OBSERVER,"base":"r","action":"apply"}),
            json!({"observer":OBSERVER,"base":"r","plugin":"list"}),
        ] {
            assert!(
                watches
                    .control(
                        &Context::default(),
                        input,
                        "d",
                        &plugins::Endpoint::Service("u".into()),
                        "r"
                    )
                    .is_err()
            );
        }
        assert_eq!(Arc::strong_count(&watches.workers), 1);
    }

    #[test]
    #[ignore = "started by test_formo_model_observers with a temporary document"]
    fn live_desktop_observer() {
        let (base, endpoint, call) = desktop_session();
        let query = json!({"version":1,"action":"query","steps":[]});
        let initial = call(query.clone(), &base);
        let doc = initial["document_id"].as_str().unwrap();
        let url = endpoint.key().to_owned();
        let ctx = Context::default();
        let mut watches = Watches::default();
        let control = |w: &mut Watches, body: Value, head: &str| {
            let value = super::super::model_input(&body.to_string(), Some(head)).unwrap();
            w.control(&ctx, value, doc, &endpoint, head).unwrap()
        };
        let wait = |w: &mut Watches, head: &str| {
            let mut lines = vec![];
            let start = Instant::now();
            loop {
                w.tick(&ctx, doc, &url, head, &mut lines);
                if w.entries.is_empty()
                    || w.entries.iter().all(|entry| {
                        !entry.initial && entry.requested.is_none() && entry.next == head
                    })
                {
                    return lines
                        .iter()
                        .map(|line| serde_json::from_str(line).unwrap())
                        .collect::<Vec<Value>>();
                }
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "notification never arrived"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let subscribe = json!({"observer":OBSERVER,"limit":1,"filter":{"topics":["geometry"]}});
        let cancel = json!({"observer":"cancel","name":OBSERVER});
        control(&mut watches, subscribe.clone(), &base);
        let started = wait(&mut watches, &base);
        assert_eq!(started[0]["matched"], 0);
        assert!(started[0].get("plugin").is_none());
        let steps = json!([
            {"op":"box","size":[100,200,300],"as":"column"},
            {"op":"make_component","target":{"ref":"column"}},
            {"op":"instance","target":{"ref":"column"},"origin":[400,0,0]},
            {"op":"set_document_data","plugin":"org.columns","value":{"count":2}},
            {"op":"define_layer","name":"Joinery"},
            {"op":"activate_layer","name":"Joinery"}
        ]);
        assert!(
            call(json!({"version":1,"action":"preview","steps":steps}), &base)["events"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let failed = call(
            json!({"version":1,"action":"apply","steps":[steps[0],{"op":"get","target":{"id":"absent"}}]}),
            &base,
        );
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["revision"], base);
        assert!(wait(&mut watches, &base).is_empty());

        let created = call(json!({"version":1,"action":"apply","steps":steps}), &base);
        let applied = created["revision"].as_str().unwrap();
        let one = wait(&mut watches, applied);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0]["plugin"]["data"]["net_objects"], 2);
        let objects = created["events"][0]["changes"]["created"]
            .as_array()
            .unwrap();
        let cast = json!({"version":1,"action":"query","steps":[{"op":"cast_rays",
            "targets":[{"id":objects[0]},{"id":objects[1]}],
            "rays":[{"origin":[50,100,900],"direction":[0,0,-1]}]}]});
        let hit = call(cast.clone(), applied);
        assert!(hit["results"][0]["items"][0]["id"].is_string());
        views::tests::with_images(&ctx, doc, applied, || {
            assert_eq!(call(cast.clone(), applied), hit)
        });
        assert!(wait(&mut watches, applied).is_empty());

        // Coalesce edits while retaining both committed transactions.
        let undo = call(json!({"version":1,"action":"undo","steps":[]}), applied);
        let redo = call(
            json!({"version":1,"action":"redo","steps":[]}),
            undo["revision"].as_str().unwrap(),
        );
        let head = redo["revision"].as_str().unwrap();
        assert_eq!(call(cast, head)["results"], hit["results"]);
        let both = wait(&mut watches, head);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0]["next"], undo["revision"]);
        assert_eq!(both[0]["plugin"]["data"]["undos"], 1);
        assert_eq!(both[1]["plugin"]["data"]["redos"], 1);
        assert_eq!(both[1]["next"], head);
        assert!(wait(&mut watches, head).is_empty());
        assert_eq!(
            control(&mut watches, json!({"observer":"list"}), head)["observers"][0]["next"],
            head
        );
        control(&mut watches, cancel.clone(), head);
        assert!(watches.entries.is_empty());

        control(
            &mut watches,
            json!({"observer":OBSERVER,"since":&base,"limit":1,"filter":{"actions":["redo"]}}),
            head,
        );
        let replay = wait(&mut watches, head);
        assert_eq!(replay.len(), 2); // startup receipt, then the only matching page
        assert_eq!(replay[0]["next"], applied);
        assert!(replay[0].get("plugin").is_none());
        assert_eq!(replay[1], both[1]);
        control(&mut watches, cancel.clone(), head);
        // A placement ID selects the family only when it is its prototype.
        for (filter, matches) in [
            (json!({"definitions":[objects[0]]}), 3),
            (json!({"definitions":[objects[1]]}), 0),
            (json!({"affected":{"active_layer":true}}), 3),
            (json!({"affected":{"document_data":["org.columns"]}}), 3),
            (
                json!({"affected":{"resource_libraries":["org.columns"]}}),
                0,
            ),
        ] {
            control(
                &mut watches,
                json!({"observer":OBSERVER,"since":&base,"filter":filter}),
                head,
            );
            let page = wait(&mut watches, head);
            assert_eq!(page.len(), 1);
            assert_eq!(page[0]["next"], head);
            assert_eq!(page[0]["matched"], matches);
            assert_eq!(page[0].get("plugin").is_some(), matches != 0);
            control(&mut watches, cancel.clone(), head);
        }
        let before = call(query.clone(), head);
        control(
            &mut watches,
            json!({"observer":OBSERVER,"since":"wrong_document"}),
            head,
        );
        let gap = wait(&mut watches, head);
        assert_eq!(gap[0]["error"], "resync_required");
        assert!(watches.entries.is_empty());

        for (document, endpoint) in [("another", url.as_str()), (doc, "other")] {
            control(&mut watches, subscribe.clone(), head);
            let mut late = vec![];
            watches.tick(&ctx, document, endpoint, head, &mut late);
            assert!(watches.entries.is_empty());
            assert!(!late[0].contains("plugin"));
        }
        control(&mut watches, subscribe.clone(), head);
        wait(&mut watches, head);
        call(json!({"plugin":"revoke_modeling"}), head);
        assert_eq!(wait(&mut watches, head)[0]["error"], "cancelled");
        control(&mut watches, subscribe, head);
        wait(&mut watches, head);
        call(json!({"plugin":"unload","id":"formo.info"}), head);
        assert_eq!(wait(&mut watches, head)[0]["error"], "cancelled");
        assert_eq!(call(query, head), before);
    }
}
