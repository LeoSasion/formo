// SPDX-License-Identifier: GPL-3.0-or-later
//! One worker per authorized root binding, drawn from the common observer
//! limit. Never wait for a guest on the document or window close path.
use super::{
    Arc, Cancellation, Context, Entry, Failure, Receiver, SyncSender, TryRecvError, Value, json,
    mpsc, plugins, stopped,
};
use formo_plugin_host::lifecycle::{DocumentFilter, DocumentKey, DocumentNotice, Phase};

pub(super) enum Message {
    Ready(Cancellation),
    Delivered(Option<DocumentNotice>),
}
pub(super) type Receipt = Receiver<Result<Message, Failure>>;

pub(super) struct Watch {
    pub name: String,
    filter: DocumentFilter,
    send: SyncSender<(DocumentKey, Phase)>,
    messages: Option<Receipt>,
    stop: Option<Cancellation>,
    active: bool,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.cancel();
        }
    }
}

impl Watch {
    pub(super) fn spawn(
        ctx: &Context,
        name: String,
        initial: DocumentKey,
        filter: DocumentFilter,
        slot: Arc<()>,
    ) -> Result<Self, Failure> {
        let (send, work) = mpsc::sync_channel(1);
        let (tx, messages) = mpsc::sync_channel(1);
        let watch = Self {
            name: name.clone(),
            filter: filter.clone(),
            send,
            messages: Some(messages),
            stop: None,
            active: false,
        };
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("document-observer".into())
            .spawn(move || {
                let _slot = slot;
                let publish = |message| {
                    tx.send(message).map_err(|_| stopped())?;
                    ctx.request_repaint();
                    Ok::<_, Failure>(())
                };
                let run = || {
                    let granted = filter.phases.clone();
                    let mut sub = plugins::registry()?.0.subscribe_document(
                        Entry::Workbench,
                        &name,
                        &initial,
                        filter,
                        &granted,
                    )?;
                    // Wait for the desktop to recheck this exact scope before
                    // allowing even the attachment callback into the guest.
                    publish(Ok(Message::Ready(sub.cancellation())))?;
                    while let Ok((key, phase)) = work.recv() {
                        if !plugins::available(&name, false, &[]) {
                            return Err(stopped());
                        }
                        let notice = sub.notify(key, phase, &granted)?;
                        if phase != Phase::Attached {
                            // The former owner's receiver may already be gone.
                            // Never send this result to the next document.
                            let _ = tx.try_send(Ok(Message::Delivered(notice)));
                            break;
                        }
                        publish(Ok(Message::Delivered(notice)))?;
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
        json!({"name":self.name,"document":self.filter,"pending":!self.active})
    }

    pub(super) fn tick(&mut self, key: &DocumentKey) -> Result<Option<Value>, Failure> {
        if !plugins::available(&self.name, false, &[]) {
            return Err(stopped());
        }
        let m = match self.messages.as_ref().ok_or_else(stopped)?.try_recv() {
            Ok(m) => m?,
            Err(TryRecvError::Disconnected) => return Err(stopped()),
            Err(TryRecvError::Empty) => return Ok(None),
        };
        match m {
            Message::Ready(stop) => {
                self.stop = Some(stop);
                self.send
                    .try_send((key.clone(), Phase::Attached))
                    .map_err(|_| stopped())?;
                Ok(None)
            }
            Message::Delivered(result) => {
                self.active = true;
                Ok(result.filter(|n|n.key==*key).map(|note|
                    json!({"observer":self.name,"key":note.key,"phase":note.phase,"output":note.output})))
            }
        }
    }

    /// Retire only a confirmed subscription. Dropping a pending or revoked
    /// one cancels it without starting any new guest work.
    pub(super) fn finish(mut self, key: &DocumentKey, phase: Phase) -> Option<Receipt> {
        if !self.active || phase == Phase::Attached || !plugins::available(&self.name, false, &[]) {
            return None;
        }
        self.send.try_send((key.clone(), phase)).ok()?;
        self.stop.take();
        self.messages.take()
    }
}

#[cfg(test)]
mod tests {
    use super::super::Watches;
    use super::*;
    use plugins::live_tests::desktop_session;
    use std::time::{Duration, Instant};

    const NAME: &str = "formo.info.document";
    const AWAIT: Duration = Duration::from_secs(10);

    #[test]
    #[ignore = "test_formo_model_observers supplies a temporary loopback document"]
    fn live_document_observer() {
        let (base, endpoint, call) = desktop_session();
        let query = json!({"version":1,"action":"query","steps":[]});
        let before = call(query.clone(), &base);
        let doc = before["document_id"].as_str().unwrap();
        let url = endpoint.key().to_owned();
        let ctx = Context::default();
        let mut watches = Watches::default();
        let listing = call(json!({"plugin":"list"}), &base);
        assert_eq!(listing["document_observers"][0]["name"], NAME);
        for list in ["tools", "view_observers"] {
            assert!(
                !listing[list]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|item| item["name"] == NAME)
            );
        }

        let control = |w: &mut Watches, body: Value| {
            let value = super::super::super::model_input(&body.to_string(), Some(&base)).unwrap();
            w.control(&ctx, value, doc, &endpoint, &base)
        };
        let start = |w: &mut Watches, phases: Value| {
            let cmd = json!({"observer":NAME,"document":{"version":1,"phases":phases}});
            assert_eq!(control(w, cmd.clone()).unwrap()["starting"], NAME);
            assert!(control(w, cmd).is_err());
            let mut lines = vec![];
            let timer = Instant::now();
            loop {
                w.tick(&ctx, doc, &url, &base, &mut lines);
                assert_eq!(w.documents.len(), 1, "{lines:?}");
                if w.documents[0].active {
                    break;
                }
                assert!(timer.elapsed() < AWAIT);
                std::thread::sleep(Duration::from_millis(2));
            }
            let info = control(w, json!({"observer":"list"})).unwrap();
            assert_eq!(info["observers"][0]["pending"], false);
            lines
        };
        let settled = |w: &Watches| {
            let timer = Instant::now();
            while Arc::strong_count(&w.workers) != 1 {
                assert!(timer.elapsed() < AWAIT);
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let mut sessions = std::collections::HashSet::new();
        for phase in [
            Phase::Switched,
            Phase::Replaced,
            Phase::Closed,
            Phase::LeftRoot,
        ] {
            let events = start(&mut watches, json!(["attached", phase]));
            assert_eq!(events.len(), 1);
            let a: Value = serde_json::from_str(&events[0]).unwrap();
            assert_eq!(a["key"]["document"], doc);
            assert_eq!(a["key"]["revision"], base);
            assert!(sessions.insert(a["key"]["session"].as_u64().unwrap()));
            assert_eq!(a["output"], json!({"phase":"attached","active":true}));
            // The native lookup key is the public document ID. Only the
            // service binding has a private address to check for leakage.
            if let plugins::Endpoint::Service(address) = &endpoint {
                assert!(!events[0].contains(address));
            }
            let mut receipts = watches.finish(doc, &url, &base, phase);
            assert_eq!(receipts.len(), 1);
            assert!(watches.finish(doc, &url, &base, phase).is_empty());
            assert!(watches.documents.is_empty() && watches.binding.is_none());
            let old = receipts.pop().unwrap();
            let Message::Delivered(Some(end)) = old.recv_timeout(AWAIT).unwrap().unwrap() else {
                panic!()
            };
            assert_eq!(end.phase, phase);
            assert_eq!(json!(end.key), a["key"]);
            assert_eq!(end.output, json!({"phase":phase,"active":false}));
            assert!(old.recv_timeout(AWAIT).is_err());
            settled(&watches);
        }
        // Filtered, revoked, pending and mismatched bindings never receive
        // a terminal notification meant for another owner.
        assert!(start(&mut watches, json!(["closed"])).is_empty());
        let old = watches
            .finish(doc, &url, &base, Phase::Switched)
            .pop()
            .unwrap();
        assert!(matches!(
            old.recv_timeout(AWAIT).unwrap().unwrap(),
            Message::Delivered(None)
        ));
        settled(&watches);

        for (d, u) in [("other", url.as_str()), (doc, "other")] {
            start(&mut watches, json!(["closed"]));
            assert!(watches.finish(d, u, &base, Phase::Closed).is_empty());
            settled(&watches);
        }
        start(&mut watches, json!(["attached", "closed"]));
        control(&mut watches, json!({"observer":"cancel","name":NAME})).unwrap();
        assert!(watches.finish(doc, &url, &base, Phase::Closed).is_empty());
        settled(&watches);
        control(
            &mut watches,
            json!({"observer":NAME,"document":{"version":1,"phases":["attached","closed"]}}),
        )
        .unwrap();
        assert!(watches.finish(doc, &url, &base, Phase::Closed).is_empty());
        settled(&watches);

        // Revocation affects only the guest. Verify the loopback document
        // and undo position after all callbacks from these independent scopes.
        start(&mut watches, json!(["closed"]));
        assert_eq!(
            call(json!({"plugin":"unload","id":"formo.info"}), &base)["unloaded"],
            "formo.info"
        );
        assert!(watches.finish(doc, &url, &base, Phase::Closed).is_empty());
        settled(&watches);
        assert_eq!(call(query, &base), before);
    }
}
