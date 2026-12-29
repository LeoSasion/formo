use std::{
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use eframe::egui::{self, Align, Color32, Context, Layout, Rect, RichText, Ui, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Tool, Workbench, components::png_thumbnail};
use crate::{
    api::{self, Update},
    chrome,
    viewport::ViewportResponse,
};

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_text.rs"]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::line_glyphs;
type Segments = Vec<[[f32; 3]; 2]>;

#[derive(Clone, PartialEq, Serialize)]
struct Fields {
    text: String,
    font: String,
    bold: bool,
    italic: bool,
    height: String,
    depth: String,
}

#[derive(Deserialize)]
struct Params {
    text: String,
    font: String,
    bold: bool,
    italic: bool,
    height: f64,
    thickness: f64,
}

#[derive(Deserialize)]
struct Options {
    fonts: Vec<String>,
    params: Option<Params>,
}

#[derive(Deserialize)]
struct WirePreview {
    token: String,
    png: String,
    edges: Segments,
}

struct Preview {
    token: String,
    edges: Segments,
    image: Option<egui::TextureHandle>,
    #[cfg(not(target_arch = "wasm32"))]
    native: Option<native::Prepared>,
}

enum Answer {
    #[cfg(not(target_arch = "wasm32"))]
    Native(Fields, Result<native::Prepared, String>),
    Options(Result<Options, String>),
    Preview(Fields, Result<WirePreview, String>),
}

struct Editor {
    target: Option<String>,
    fields: Option<Fields>,
    fonts: Vec<String>,
    prepared: Option<(Fields, Preview)>,
    requested: Option<Fields>,
    in_flight: bool,
    changed_at: f64,
    error: Option<String>,
}

pub(super) struct SolidText {
    editor: Option<Editor>,
    placement: Option<Preview>,
    generation: u64,
    messages: (Sender<(u64, Answer)>, Receiver<(u64, Answer)>),
}

impl Default for SolidText {
    fn default() -> Self {
        Self {
            editor: None,
            placement: None,
            generation: 0,
            messages: mpsc::channel(),
        }
    }
}

impl SolidText {
    fn fetch<T: serde::de::DeserializeOwned>(
        &self,
        ctx: &Context,
        request: api::Request,
        answer: impl FnOnce(Result<T, String>) -> Answer + Send + 'static,
    ) {
        let sender = self.messages.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        api::fetch(request, move |data| {
            let decoded = data.and_then(super::delivery::decode);
            if sender.send((generation, answer(decoded))).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn close(&mut self) {
        self.generation += 1;
        self.editor = None;
        self.placement = None;
    }
}

impl Workbench {
    pub(super) fn solid_text_target(&self) -> Option<String> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        let row = self.outliner_groups.iter().find(|group| group.id == *id)?;
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            // Inside a pristine sign a click picks a letter's face. Only
            // the explicit exit-and-edit command can use its parent.
            if self.part_selection.as_ref().is_some_and(|p| {
                self.edit_path.is_empty() || !p.matches(&self.selected)
            }) || !self.hidden_selection.is_empty()
                || !self.selected_guides.is_empty()
                || !self.annotations.selected_dimensions.is_empty()
                || !self.annotations.selected_labels.is_empty()
                || self.edit_instances.is_some() || row.locked || row.hidden
            {
                return None;
            }
            if !self.edit_path.is_empty() {
                let [sign] = self.python_console.edit_ids.as_slice() else {
                    return None;
                };
                if row.parent.as_ref() != Some(sign) || row.depth != 1 || row.component {
                    return None;
                }
            }
        }
        if row.solid_text && !row.locked && !row.hidden {
            return Some(row.id.clone());
        }
        if !self.edit_path.is_empty() {
            return self
                .outliner_groups
                .iter()
                .find(|group| {
                    row.parent.as_deref() == Some(&group.id)
                        && group.solid_text
                        && !group.locked
                        && !group.hidden
                })
                .map(|group| group.id.clone());
        }
        None
    }

    pub(super) fn open_solid_text(&mut self, ctx: &Context, target: Option<String>) {
        if self.session.is_none() || self.busy || self.is_native() && !self.edit_path.is_empty() {
            return;
        }
        self.set_tool(Tool::Select);
        self.solid_text.close();
        self.solid_text.editor = Some(Editor {
            target: target.clone(),
            fields: None,
            fonts: Vec::new(),
            prepared: None,
            requested: None,
            in_flight: true,
            changed_at: 0.0,
            error: None,
        });
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            self.native_text_options(ctx, target.as_deref());
            return;
        }
        if let Some(mut url) = self.session_url("solid-text") {
            if let Some(id) = target {
                url.push_str(&format!("?id={id}"));
            }
            self.solid_text
                .fetch(ctx, api::Request::get(url), Answer::Options);
        }
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(super) fn text_test_ready(&self) -> bool {
        let Some(e) = &self.solid_text.editor else {
            panic!("text editor closed")
        };
        assert!(e.error.is_none(), "{:?}", e.error);
        e.prepared.is_some()
    }
    pub(super) fn solid_text_modal(&self) -> bool {
        self.solid_text.editor.is_some()
    }

    pub(super) fn solid_text_placement(&self) -> bool {
        self.solid_text.placement.is_some()
    }

    pub(super) fn cancel_solid_text_placement(&mut self) -> bool {
        self.solid_text.placement.take().is_some()
    }

    pub(super) fn solid_text_dialog(&mut self, ctx: &Context) {
        let Some(mut editor) = self.solid_text.editor.take() else {
            return;
        };
        let time = ctx.input(|input| input.time);
        while let Ok((generation, reply)) = self.solid_text.messages.1.try_recv() {
            if generation != self.solid_text.generation {
                continue;
            }
            editor.in_flight = false;
            match reply {
                #[cfg(not(target_arch = "wasm32"))]
                Answer::Native(fields, result) => {
                    if editor.fields.as_ref() == Some(&fields) {
                        match result {
                            Ok(data) => editor.prepared = Some((fields, Preview::native(data))),
                            Err(error) => editor.error = Some(error),
                        }
                    }
                }
                Answer::Options(Ok(options)) => {
                    editor.fields = Some(self.text_fields(options.params, &options.fonts));
                    editor.fonts = options.fonts;
                    if editor.fonts.is_empty() {
                        editor.error = Some(
                            self.t("No supported fonts are available.", "没有可用的字体。")
                                .into(),
                        );
                    }
                }
                Answer::Preview(fields, result) if editor.fields.as_ref() == Some(&fields) => {
                    let prepared = result.and_then(|wire| {
                        let png = STANDARD
                            .decode(wire.png)
                            .map_err(|error| error.to_string())?;
                        let image = png_thumbnail(png)?;
                        Ok(Preview {
                            #[cfg(not(target_arch = "wasm32"))]
                            native: None,
                            image: Some(ctx.load_texture(
                                format!("solid-text-{}", wire.token),
                                image,
                                egui::TextureOptions::LINEAR,
                            )),
                            token: wire.token,
                            edges: wire.edges,
                        })
                    });
                    match prepared {
                        Ok(preview) => editor.prepared = Some((fields, preview)),
                        Err(error) => editor.error = Some(error),
                    }
                }
                Answer::Options(Err(error)) => editor.error = Some(error),
                Answer::Preview(..) => {}
            }
        }
        let mut proceed = false;
        let mut cancel = false;
        let compact = ctx.content_rect().height() < 620.0;
        let response =
            chrome::modal_inset(ctx, "solid text", if compact { 16 } else { 24 }, |ui| {
                if compact {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.spacing_mut().interact_size.y = 29.0;
                }
                let width = chrome::dialog_width(ctx, 510.0);
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.heading(if editor.target.is_some() {
                        self.t("Edit 3D text", "编辑立体文字")
                    } else {
                        self.t("3D text", "立体文字")
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel |= self
                            .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                            .clicked();
                    });
                });
                let current = editor
                    .prepared
                    .as_ref()
                    .filter(|(fields, _)| editor.fields.as_ref() == Some(fields));
                let (preview_frame, _) = ui.allocate_exact_size(
                    Vec2::new(width, if compact { 68.0 } else { 126.0 }),
                    egui::Sense::hover(),
                );
                ui.painter().rect(
                    preview_frame,
                    0,
                    chrome::colors(ui).panel,
                    egui::Stroke::new(1.0_f32, chrome::colors(ui).line),
                    egui::StrokeKind::Inside,
                );
                if let Some((_, preview)) = current {
                    let image_frame = Rect::from_center_size(
                        preview_frame.center(),
                        Vec2::splat(preview_frame.height() - 2.0),
                    );
                    if let Some(image)=&preview.image{
                    ui.painter().image(
                        image.id(),
                        image_frame,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );}
                    #[cfg(not(target_arch="wasm32"))]
                    if preview.native.is_some(){preview.draw_letters(ui,preview_frame);}
                } else if editor.in_flight {
                    ui.put(
                        Rect::from_center_size(preview_frame.center(), Vec2::splat(23.0)),
                        egui::Spinner::new(),
                    );
                }
                if let Some(fields) = &mut editor.fields {
                    let before = fields.clone();
                    self.text_form(ui, fields, &editor.fonts, width);
                    if before != *fields {
                        editor.prepared = None;
                        editor.error = None;
                        editor.changed_at = time;
                        if !editor.in_flight {
                            editor.requested = None;
                        }
                    }
                }
                if let Some(error) = &editor.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                let ready = editor
                    .prepared
                    .as_ref()
                    .is_some_and(|(fields, _)| editor.fields.as_ref() == Some(fields));
                #[cfg(not(target_arch = "wasm32"))]
                let ready = ready
                    && match editor.target.as_ref() {
                        Some(id) if self.is_native() => {
                            let previous = self
                                .outliner_groups
                                .iter()
                                .find(|r| &r.id == id)
                                .and_then(|r| r.text_settings.as_ref());
                            let next = editor
                                .prepared
                                .as_ref()
                                .and_then(|(_, p)| p.native.as_ref());
                            previous
                                .zip(next)
                                .is_some_and(|(old, data)| old != &data.settings)
                        }
                        _ => true,
                    };
                if self.is_native() && editor.target.is_some() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        self.t(
                            "Replacing the letters removes the previous letter groups. The sign stays in place.",
                            "替换会移除原有逐字子组，保留整组位置。",
                        ),
                    );
                }
                chrome::dialog_footer(ui, |ui| {
                    let label = if self.is_native() && editor.target.is_some() {
                        self.t("Confirm replacement", "确认替换原字组")
                    } else if editor.target.is_some() {
                        self.t("Apply", "应用")
                    } else {
                        self.t("Place text", "放置文字")
                    };
                    let apply = ui.add_enabled(ready && !self.busy, chrome::dialog_primary(label));
                    #[cfg(feature = "qa-benchmark")]
                    ui.data_mut(|d| {
                        let id = egui::Id::new("qa-sign-apply");
                        if apply.enabled() {
                            d.insert_temp(id, apply.rect.center());
                        } else {
                            d.remove::<egui::Pos2>(id);
                        }
                    });
                    proceed |= apply.clicked();
                    cancel |= ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked();
                });
            });
        if cancel || response.should_close() {
            self.solid_text.close();
            return;
        }
        if proceed && let Some((_, preview)) = editor.prepared.take() {
            if editor.target.is_some() {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(data) = preview.native {
                    self.commit_text(ctx, data, [0.; 3], None, editor.target);
                    return;
                }
                self.command(
                    ctx,
                    json!({"op":"solid_text_edit", "token":preview.token}),
                    Update::OutlinerPicked,
                );
            } else {
                self.solid_text.placement = Some(preview);
            }
            return;
        }
        if !editor.in_flight
            && let Some(fields) = &editor.fields
            && editor.requested.as_ref() != Some(fields)
            && !fields.text.trim().is_empty()
            && !fields.font.is_empty()
            && !fields.height.trim().is_empty()
            && !fields.depth.trim().is_empty()
        {
            let remaining = 0.16 - (time - editor.changed_at);
            if remaining > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            } else if self.is_native() {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    editor.requested = Some(fields.clone());
                    editor.in_flight = true;
                    self.native_text_preview(ctx, fields.clone());
                }
            } else if let Some(url) = self.session_url("solid-text-preview") {
                let fields = fields.clone();
                let Ok(mut body) = serde_json::to_value(&fields) else {
                    return;
                };
                body["id"] = json!(editor.target);
                editor.requested = Some(fields.clone());
                editor.in_flight = true;
                self.solid_text
                    .fetch(ctx, api::json_request(url, body), move |preview| {
                        Answer::Preview(fields, preview)
                    });
            }
        }
        self.solid_text.editor = Some(editor);
    }

    fn text_fields(&self, params: Option<Params>, fonts: &[String]) -> Fields {
        let params = params.unwrap_or_else(|| Params {
            text: "FORMO · 方墨".into(),
            font: fonts
                .iter()
                .find(|font| font.starts_with("Source Han Sans"))
                .or_else(|| fonts.first())
                .cloned()
                .unwrap_or_default(),
            bold: true,
            italic: false,
            height: 0.25,
            thickness: 0.05,
        });
        fn mm(value: f64) -> String {
            let digits = format!("{:.9}", 1000.0 * value);
            format!("{} mm", digits.trim_end_matches('0').trim_end_matches('.'))
        }
        Fields {
            text: params.text,
            font: params.font,
            bold: params.bold,
            italic: params.italic,
            height: mm(params.height),
            depth: mm(params.thickness),
        }
    }

    fn text_form(&self, ui: &mut Ui, fields: &mut Fields, fonts: &[String], width: f32) {
        ui.label(RichText::new(self.t("Text", "文字")).color(chrome::colors(ui).muted));
        let _input = ui.add(chrome::dialog_input(
            egui::TextEdit::singleline(&mut fields.text).char_limit(120),
        ));
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-sign-text"), _input.rect.center()));
        ui.label(RichText::new(self.t("Typeface", "字体")).color(chrome::colors(ui).muted));
        let _font_picker = chrome::combo_box("solid-text-font")
            .width(width)
            .selected_text(&fields.font)
            .show_ui(ui, |ui| {
                for font in fonts {
                    let row = chrome::combo_option(ui, &mut fields.font, font.clone(), font);
                    #[cfg(feature = "qa-benchmark")]
                    if font == "Arial" {
                        let clip = ui.clip_rect();
                        ui.data_mut(|data| {
                            data.insert_temp(egui::Id::new("qa-sign-menu"), clip.center());
                            data.insert_temp(egui::Id::new("qa-sign-row-Arial"), row.rect.center());
                            let id = egui::Id::new("qa-sign-Arial");
                            if clip.contains(row.rect.center()) {
                                data.insert_temp(id, row.rect.center());
                            } else {
                                data.remove::<egui::Pos2>(id);
                            }
                        });
                    }
                    if row.clicked() {
                        ui.close();
                    }
                }
            });
        #[cfg(feature = "qa-benchmark")]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("qa-sign-font"),
                _font_picker.response.rect.center(),
            )
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut fields.bold, self.t("Bold", "粗体"));
            ui.checkbox(&mut fields.italic, self.t("Italic", "斜体"));
        });
        ui.columns(2, |cols| {
            for ((ui, label), text) in cols
                .iter_mut()
                .zip([
                    self.t("Text height", "文字高度"),
                    self.t("Extrusion depth", "挤出厚度"),
                ])
                .zip([&mut fields.height, &mut fields.depth])
            {
                ui.label(RichText::new(label).color(chrome::colors(ui).muted));
                ui.add(chrome::dialog_input(
                    egui::TextEdit::singleline(text).char_limit(80),
                ));
            }
        });
    }

    pub(super) fn paint_solid_text_placement(&self, ui: &Ui, response: &ViewportResponse) {
        if let (Some(preview), Some(point)) = (&self.solid_text.placement, response.point) {
            self.viewport.draw_solid_text_preview(
                ui.painter(),
                &preview.edges,
                point.position,
                response.plane_surface,
            );
        }
    }

    pub(super) fn accept_solid_text_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        if !self.solid_text_placement() {
            return false;
        }
        if response.clicked
            && let Some(point) = response.point
            && !self.busy
        {
            let preview = self.solid_text.placement.take().unwrap();
            let normal = response.plane_surface;
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(data) = preview.native {
                self.commit_text(
                    ctx,
                    data,
                    response
                        .anchor
                        .map_or_else(|| point.position.map(f64::from), |p| p.position),
                    normal,
                    None,
                );
                return true;
            }
            self.command(
                ctx,
                json!({"op":"solid_text_place", "token":preview.token,
                "point":point.position, "normal":normal}),
                Update::OutlinerPicked,
            );
        }
        true
    }
}
