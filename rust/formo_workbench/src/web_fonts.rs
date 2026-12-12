//! The UI subset is embedded. Only document titles can require more Medium
//! glyphs. Never send the title itself to the static font server.
use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use ab_glyph::{Font, FontRef};
use eframe::egui::{Context, FontData};

use crate::{api, chrome};

type Shard = (u32, Option<Vec<u8>>);

pub(crate) struct HeadingFonts {
    inter: FontRef<'static>,
    ui: FontRef<'static>,
    regular: FontRef<'static>,
    retry_after: HashMap<u32, f64>,
    tx: mpsc::Sender<Shard>,
    rx: mpsc::Receiver<Shard>,
}

impl HeadingFonts {
    pub(crate) fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            inter: FontRef::try_from_slice(chrome::INTER_MEDIUM).unwrap(),
            ui: FontRef::try_from_slice(chrome::HAN_MEDIUM).unwrap(),
            regular: FontRef::try_from_slice(chrome::HAN_REGULAR).unwrap(),
            retry_after: HashMap::new(),
            tx,
            rx,
        }
    }

    pub(crate) fn request(&mut self, ctx: &Context, doc: &api::Snapshot) {
        let now = ctx.input(|i| i.time);
        let titles = std::iter::once(doc.name.as_str())
            .chain(doc.views.iter().map(|v| v.name.as_str()))
            .chain(doc.sheets.iter().flat_map(|s| {
                let (number, title) = s.number_and_title();
                [number, title]
            }));
        for c in titles.flat_map(str::chars) {
            if c.is_ascii()
                || self.inter.glyph_id(c).0 != 0
                || self.ui.glyph_id(c).0 != 0
                || self.regular.glyph_id(c).0 == 0
            {
                continue;
            }
            // Same disjoint ranges as scripts/workbench_web_fonts.py.
            let code = c as u32;
            let page = if (0x3000..0xa000).contains(&code) {
                code / 1024
            } else {
                0
            };
            if self.retry_after.get(&page).is_some_and(|&t| now < t) {
                continue;
            }
            self.retry_after.insert(page, f64::INFINITY);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let req = ehttp::Request::get(format!("fonts/medium-{page}.otf"));
            ehttp::fetch(req, move |response| {
                let bytes = response.ok().filter(|r| r.ok).and_then(|r| {
                    let font = FontRef::try_from_slice(&r.bytes).ok()?;
                    (font.glyph_id(c).0 != 0).then_some(r.bytes)
                });
                let _ = tx.send((page, bytes));
                ctx.request_repaint();
            });
        }
    }

    pub(crate) fn poll(&mut self, ctx: &Context) {
        let mut pending = None;
        for (page, bytes) in self.rx.try_iter() {
            let Some(bytes) = bytes else {
                self.retry_after.insert(page, ctx.input(|i| i.time) + 5.0);
                continue;
            };
            let defs = pending.get_or_insert_with(|| ctx.fonts(|f| f.definitions().clone()));
            let key = format!("Han Medium {page}");
            defs.font_data
                .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            let chain = defs.families.get_mut(&chrome::heading_family()).unwrap();
            chain.insert(chain.len() - 1, key);
        }
        if let Some(defs) = pending {
            ctx.set_fonts(defs);
            ctx.request_repaint();
        }
    }
}
