use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
};

use eframe::egui::{self, Button, Context, RichText, Ui, WidgetInfo, WidgetType, vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    api::{self, PickedFile, Request, Update},
    viewport::{WatermarkLayer, WatermarkLayout, WatermarkPlacement, decode_surface_png},
};

use super::{AppearanceSnapshot, Preset, Workbench, chrome, editor::style_field};

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp"];
const ROW_HEIGHT: f32 = 36.0;

#[derive(Clone, Deserialize, PartialEq)]
pub(super) struct Watermark {
    #[serde(flatten)]
    pub(super) data: formo_api::Watermark,
    #[serde(skip)]
    pub(super) png: Option<std::sync::Arc<String>>,
}

impl std::ops::Deref for Watermark {
    type Target = formo_api::Watermark;
    fn deref(&self) -> &Self::Target {
        &self.data
    }
}
impl std::ops::DerefMut for Watermark {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.data
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn native_rows(bundle: &formo_api::WatermarkBundle) -> Vec<Watermark> {
    bundle
        .stack
        .marks
        .iter()
        .map(|m| Watermark {
            data: m.clone(),
            png: Some(bundle.images[&m.image_key].clone()),
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "watermark_native.rs"]
mod native;

type PickerResult = Result<Option<PickedFile>, String>;

struct Picker {
    result: mpsc::Receiver<PickerResult>,
    owns_busy: bool,
    #[cfg(not(target_arch = "wasm32"))]
    target: Option<native::Target>,
}

enum Thumbnail {
    Loading(mpsc::Receiver<Result<Vec<u8>, String>>),
    Ready(Option<ThumbnailImage>),
}

struct ThumbnailImage {
    size: [usize; 2],
    rgba: Vec<u8>,
    textures: [Option<egui::TextureHandle>; 4],
}

impl ThumbnailImage {
    fn texture(
        &mut self,
        ctx: &Context,
        key: &str,
        mask: bool,
        repeat: bool,
    ) -> &egui::TextureHandle {
        let index = 2 * usize::from(mask) + usize::from(repeat);
        self.textures[index].get_or_insert_with(|| {
            let image = if mask {
                let coverage: Vec<_> = self
                    .rgba
                    .chunks_exact(4)
                    .flat_map(|pixel| {
                        let r = u16::from(pixel[0]);
                        let g = u16::from(pixel[1]);
                        let b = u16::from(pixel[2]);
                        let a = u16::from(pixel[3]);
                        let luma = (54 * r + 183 * g + 19 * b + 128) / 256;
                        let alpha = ((a * (255 - luma) + 127) / 255) as u8;
                        [255, 255, 255, alpha]
                    })
                    .collect();
                egui::ColorImage::from_rgba_unmultiplied(self.size, &coverage)
            } else {
                egui::ColorImage::from_rgba_unmultiplied(self.size, &self.rgba)
            };
            let options = if repeat {
                egui::TextureOptions::LINEAR_REPEAT
            } else {
                egui::TextureOptions::LINEAR
            };
            ctx.load_texture(format!("watermark-{key}-{index}"), image, options)
        })
    }
}

// Leaving a text field can commit a rename and invoke a second action together.
// Wait for the rename before binding the file chooser to the new revision.
struct PendingAction {
    command: Option<Value>,
    #[cfg(not(target_arch = "wasm32"))]
    target: Option<native::Target>,
}

#[derive(Default)]
pub(super) struct WatermarkEditor {
    selected: Option<String>,
    draft: Option<Watermark>,
    picker: Option<Picker>,
    importing: bool,
    #[cfg(not(target_arch = "wasm32"))]
    removal: Option<native::Removal>,
    image_error: bool,
    reveal_selection: bool,
    queued_edit: Option<PendingAction>,
    thumbnails: HashMap<String, Thumbnail>,
}

impl WatermarkEditor {
    pub(super) fn removing(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.removal.is_some();
        #[cfg(target_arch = "wasm32")]
        false
    }
}

impl Workbench {
    pub(super) fn reset_watermark_editor(&mut self) {
        self.appearance.watermarks = WatermarkEditor::default();
    }

    pub(super) fn reconcile_watermark_selection(&mut self, snapshot: &AppearanceSnapshot) {
        let previous = &self.appearance.document.watermarks;
        let current = &snapshot.watermarks;
        if previous == current {
            return;
        }

        let previous = stack(previous);
        let current = stack(current);
        let state = &mut self.appearance.watermarks;
        let previous_row = stack_row(&previous, state.selected.as_deref());
        if state.importing
            && let Some(mark) = current.first().copied().flatten()
            && stack_row(&previous, Some(&mark.id)).is_none()
        {
            state.selected = Some(mark.id.clone());
            state.reveal_selection = true;
        }
        let current_row = stack_row(&current, state.selected.as_deref());
        if current_row.is_none() {
            let row = previous_row.unwrap_or_default().min(current.len() - 1);
            state.selected = current[row].map(|mark| mark.id.clone());
        }
        if current_row != previous_row {
            state.reveal_selection = true;
        }
        if let Some(draft) = &state.draft {
            let before = stack_row(&previous, Some(&draft.id)).and_then(|row| previous[row]);
            let after = stack_row(&current, Some(&draft.id)).and_then(|row| current[row]);
            if before != after {
                state.draft = None;
            }
        }
        state.retain_thumbnails(
            current.into_iter().flatten().chain(
                self.appearance
                    .catalog
                    .iter()
                    .flat_map(|catalog| &catalog.styles)
                    .flat_map(|preset| &preset.watermarks),
            ),
        );
    }

    pub(super) fn poll_watermarks(&mut self, ctx: &Context) {
        let state = &mut self.appearance.watermarks;
        if state.importing && !self.busy {
            state.importing = false;
            state.image_error = self.error.is_some();
        }
        if !self.busy
            && let Some(pending) = state.queued_edit.take()
        {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native()
                && (self.error.is_some() || !pending.target.is_some_and(|t| t.same_pane(self)))
            {
                return;
            }
            if let Some(command) = pending.command {
                self.edit(ctx, command);
            } else {
                self.choose_watermark_image(ctx);
            }
            return;
        }
        let Some(picker) = &state.picker else {
            return;
        };
        if self.busy && !picker.owns_busy {
            return;
        }
        let result = match picker.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Ok(None),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let target = state.picker.take().and_then(|p| p.target);
        #[cfg(target_arch = "wasm32")]
        {
            state.picker = None;
        }
        self.busy = false;
        match result {
            Ok(Some(file)) => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    if target.is_some() && target == self.watermark_target() {
                        self.import_native_watermark(ctx, &file.name, &file.bytes);
                    } else {
                        self.appearance.watermarks.image_error = true;
                    }
                    return;
                }
                if let Some(url) = self.session_url("watermark-import") {
                    self.begin();
                    self.appearance.watermarks.importing = true;
                    let url = format!(
                        "{url}?pane={}&name={}",
                        self.extra_pane().unwrap_or(1),
                        urlencoding::encode(&file.name)
                    );
                    self.modeling.snapshot(
                        Request::upload(url, file.bytes),
                        Update::Edited {
                            select_result: false,
                            line: false,
                        },
                        self.client.0.clone(),
                        ctx.clone(),
                    );
                }
            }
            Ok(None) => {}
            Err(_) => self.appearance.watermarks.image_error = true,
        }
    }

    fn choose_watermark_image(&mut self, ctx: &Context) {
        let owns_busy = !self.busy;
        if owns_busy {
            self.begin();
        }
        let (sender, result) = mpsc::channel();
        self.appearance.watermarks.picker = Some(Picker {
            result,
            owns_busy,
            #[cfg(not(target_arch = "wasm32"))]
            target: self.watermark_target(),
        });
        self.appearance.watermarks.image_error = false;
        let ctx = ctx.clone();
        let normalize = self.is_native();
        api::pick_assets(
            self.t("Images", "图像"),
            IMAGE_EXTENSIONS,
            false,
            normalize.then_some(32 * 1024 * 1024),
            move |result| {
                let result = result.map(|files| files.into_iter().next());
                #[cfg(not(target_arch = "wasm32"))]
                let result = result.and_then(|mut file| {
                    if normalize && let Some(f) = &mut file {
                        f.bytes = native::normalize(&f.bytes)
                            .ok_or_else(|| "Invalid watermark".to_owned())?;
                    }
                    Ok(file)
                });
                if sender.send(result).is_ok() {
                    ctx.request_repaint();
                }
            },
        );
    }

    pub(super) fn watermark_controls(&mut self, ui: &mut Ui) {
        egui::CollapsingHeader::new(
            RichText::new(self.t("Watermark settings", "水印设置")).strong(),
        )
        .id_salt("style-watermarks")
        .show(ui, |ui| {
            let choosing = self.appearance.watermarks.picker.is_some();
            ui.add_enabled_ui(!choosing, |ui| self.watermark_panel(ui));
        });
    }

    fn watermark_panel(&mut self, ui: &mut Ui) {
        let mut visible = self.appearance.document.watermarks_visible;
        let display = ui.checkbox(&mut visible, self.t("Display watermarks", "显示水印"));
        let mut command = display.changed().then(|| {
            if self.is_native() {
                json!({"op":"watermark_display","visible":visible})
            } else {
                json!({"op": "appearance_set", "style": {"watermarks_visible": visible}})
            }
        });

        let thumbnail_url = self.session_url(&format!(
            "watermark-image?pane={}",
            self.extra_pane().unwrap_or(1)
        ));
        let thumbnail_url = thumbnail_url.as_deref().or(self.is_native().then_some(""));
        let rows = stack(&self.appearance.document.watermarks);
        let state = &mut self.appearance.watermarks;
        let selected_row = stack_row(&rows, state.selected.as_deref()).unwrap_or_default();
        let selected = rows[selected_row].cloned();
        let picked_row = state.draw_stack(
            ui,
            &rows,
            selected_row,
            self.chinese,
            self.icons.image("model", 22.0),
            thumbnail_url,
        );
        let last_row = rows.len() - 1;
        let picked_selection = picked_row.map(|row| rows[row].map(|mark| mark.id.clone()));

        let choose = ui
            .horizontal_wrapped(|ui| {
                let choose = ui.button(self.t("Add image…", "添加图像…")).clicked();
                if ui
                    .add_enabled(selected.is_some(), Button::new(self.t("Delete", "删除")))
                    .clicked()
                    && let Some(mark) = &selected
                {
                    command = Some(json!({"op": "watermark_delete", "id": mark.id}));
                }
                let selected_id = selected.as_ref().map(|mark| mark.id.as_str());
                for (enabled, arrow, title, delta) in [
                    (selected_row > 0, "↑", self.t("Move up", "上移"), -1),
                    (selected_row < last_row, "↓", self.t("Move down", "下移"), 1),
                ] {
                    let response = ui
                        .add_enabled(enabled, Button::new(arrow))
                        .on_hover_text(title);
                    response.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, enabled && ui.is_enabled(), title)
                    });
                    if response.clicked() {
                        command = Some(
                            json!({"op": "watermark_move", "id": selected_id, "delta": delta}),
                        );
                    }
                }
                choose
            })
            .inner;

        let edit = selected.as_ref().and_then(|mark| {
            self.watermark_options(
                ui,
                mark,
                choose || command.is_some() || picked_row.is_some(),
            )
        });
        if let Some(selection) = picked_selection {
            let state = &mut self.appearance.watermarks;
            if state.selected != selection {
                state.selected = selection;
                state.draft = None;
            }
        }
        if let Some(edit) = edit {
            self.edit(ui.ctx(), edit);
            if command.is_some() || (choose && self.is_native()) {
                self.appearance.watermarks.queued_edit = Some(PendingAction {
                    command,
                    #[cfg(not(target_arch = "wasm32"))]
                    target: self.watermark_target(),
                });
            }
        } else if let Some(command) = command {
            self.edit(ui.ctx(), command);
        }
        if choose && !(self.is_native() && self.appearance.watermarks.queued_edit.is_some()) {
            self.choose_watermark_image(ui.ctx());
        }
        if self.appearance.watermarks.image_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                self.t(
                    "The selected file could not be read as an image.",
                    "无法将所选文件读取为图像。",
                ),
            );
        }
    }

    fn watermark_options(
        &mut self,
        ui: &mut Ui,
        mark: &Watermark,
        leaving_field: bool,
    ) -> Option<Value> {
        let mut draft = self
            .appearance
            .watermarks
            .draft
            .take()
            .filter(|draft| draft.id == mark.id)
            .unwrap_or_else(|| mark.clone());
        let mut patch = Map::new();
        ui.push_id(&mark.id, |ui| {
            let response = style_field(ui, self.t("Name", "名称"), 112.0, |ui, label| {
                ui.add(egui::TextEdit::singleline(&mut draft.name).desired_width(ui.available_width())).labelled_by(label)
            });
            if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                draft.name.clone_from(&mark.name);
            }
            if leaving_field || response.lost_focus() {
                record(&mut patch, "name", &draft.name, &mark.name);
            }

            ui.checkbox(&mut draft.visible, self.t("Visible", "可见"));
            record(&mut patch, "visible", &draft.visible, &mark.visible);

            choice(ui, self.t("Layer", "图层"), &mut draft.layer, [
                (WatermarkLayer::Foreground, self.t("In front of model", "模型前方")),
                (WatermarkLayer::Background, self.t("Behind model", "模型后方")),
            ]);
            record(&mut patch, "layer", &draft.layer, &mark.layer);

            choice(ui, self.t("Placement", "布局"), &mut draft.placement, [
                (WatermarkPlacement::Positioned, self.t("Positioned", "定位")),
                (WatermarkPlacement::Stretched, self.t("Stretched", "拉伸")),
                (WatermarkPlacement::Tiled, self.t("Tiled", "平铺")),
            ]);
            record(&mut patch, "placement", &draft.placement, &mark.placement);

            let opacity = style_field(ui, self.t("Opacity", "不透明度"), 125.0, |ui, label| {
                ui.spacing_mut().slider_width = (ui.available_width() - 68.0).clamp(56.0, 145.0);
                let slider = ui.add(egui::Slider::new(&mut draft.opacity, 0..=100).show_value(false)).labelled_by(label);
                let number = ui.add(egui::DragValue::new(&mut draft.opacity).range(0..=100).suffix(" %").update_while_editing(false)).labelled_by(label);
                (slider, number)
            });
            if ended(&opacity.0) || ended(&opacity.1) {
                record(&mut patch, "opacity", &draft.opacity, &mark.opacity);
            }

            let stretched = draft.placement == WatermarkPlacement::Stretched;
            let scale = ui.add_enabled_ui(!stretched, |ui| {
                style_field(ui, self.t("Scale", "比例"), 112.0, |ui, label| {
                    ui.add(egui::DragValue::new(&mut draft.scale).range(1..=200).suffix(" %").update_while_editing(false)).labelled_by(label)
                })
            }).inner;
            if ended(&scale) {
                record(&mut patch, "scale", &draft.scale, &mark.scale);
            }

            ui.add_enabled_ui(draft.placement == WatermarkPlacement::Positioned, |ui| {
                choice(ui, self.t("Position", "位置"), &mut draft.anchor, [
                    (0, self.t("Top left", "左上")),
                    (1, self.t("Top center", "顶部居中")),
                    (2, self.t("Top right", "右上")),
                    (3, self.t("Middle left", "左侧居中")),
                    (4, self.t("Center", "居中")),
                    (5, self.t("Middle right", "右侧居中")),
                    (6, self.t("Bottom left", "左下")),
                    (7, self.t("Bottom center", "底部居中")),
                    (8, self.t("Bottom right", "右下")),
                ]);
            });
            record(&mut patch, "anchor", &draft.anchor, &mark.anchor);

            ui.add_enabled(stretched, egui::Checkbox::new(&mut draft.keep_aspect, self.t("Keep aspect ratio", "保持宽高比")));
            record(&mut patch, "keep_aspect", &draft.keep_aspect, &mark.keep_aspect);

            ui.checkbox(&mut draft.create_mask, self.t("Create mask", "创建蒙版")).on_hover_text(self.t(
                "White becomes transparent; black uses the style's background color. Gray gives partial transparency. The original image is preserved.",
                "白色变为透明；黑色使用样式的背景颜色。灰色产生部分透明效果。原始图像保持不变。",
            ));
            record(&mut patch, "create_mask", &draft.create_mask, &mark.create_mask);
        });
        if patch.is_empty() || !ui.is_enabled() {
            self.appearance.watermarks.draft = Some(draft);
            None
        } else {
            Some(json!({"op": "watermark_update", "id": mark.id, "watermark": patch}))
        }
    }
}

impl WatermarkEditor {
    pub(super) fn retain_thumbnails<'a>(&mut self, marks: impl Iterator<Item = &'a Watermark>) {
        if self.thumbnails.is_empty() {
            return;
        }
        let keys: HashSet<_> = marks.map(|mark| mark.image_key.as_str()).collect();
        self.thumbnails.retain(|key, _| keys.contains(key.as_str()));
    }

    pub(super) fn paint_preset_watermarks(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        preset: &Preset,
        endpoint: &str,
        layer: WatermarkLayer,
    ) {
        let painter = painter.with_clip_rect(rect);
        let background = preset
            .style
            .background
            .map(|c| (c * 255.0).round_ties_even() as u8);
        for mark in preset
            .watermarks
            .iter()
            .rev()
            .filter(|mark| mark.layer == layer && mark.visible && mark.opacity > 0)
        {
            let repeat = mark.placement == WatermarkPlacement::Tiled;
            let Some(texture) = self.thumbnail(
                painter.ctx(),
                endpoint,
                mark,
                Some(&preset.name),
                mark.create_mask,
                repeat,
            ) else {
                continue;
            };
            let size = texture.size_vec2();
            let ([x, y, w, h], [u, v]) = mark.placement.layout(
                mark.scale,
                mark.anchor,
                mark.keep_aspect,
                [rect.width(), rect.height()],
                [size.x, size.y],
            );
            let color = if mark.create_mask {
                egui::Color32::from_rgb(background[0], background[1], background[2])
            } else {
                egui::Color32::WHITE
            }
            .gamma_multiply(f32::from(mark.opacity) / 100.0);
            painter.image(
                texture.id(),
                egui::Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h)),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(u, v)),
                color,
            );
        }
    }

    fn draw_stack(
        &mut self,
        ui: &mut Ui,
        rows: &[Option<&Watermark>],
        selected: usize,
        chinese: bool,
        model_icon: Option<egui::Image<'static>>,
        url: Option<&str>,
    ) -> Option<usize> {
        let (model_label, model_help, unnamed) = if chinese {
            (
                "模型空间",
                "此行上方的图像显示在模型前方；下方的图像显示在模型后方。",
                "未命名图像",
            )
        } else {
            (
                "Model space",
                "Images above this row appear in front of the model; images below stay behind it.",
                "Unnamed image",
            )
        };
        let mut picked = None;
        let reveal = std::mem::take(&mut self.reveal_selection);
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0_f32, chrome::colors(ui).line))
            .inner_margin(3)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let height = (ROW_HEIGHT + 2.0) * 3.0;
                let mut scroll = egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, true]);
                if reveal {
                    scroll = scroll.vertical_scroll_offset(
                        (ROW_HEIGHT + 2.0) * selected.saturating_sub(1) as f32,
                    );
                }
                scroll.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    for row in range {
                        let mark = rows[row];
                        let name = mark.map_or(model_label, |mark| {
                            if mark.name.trim().is_empty() {
                                unnamed
                            } else {
                                mark.name.as_str()
                            }
                        });
                        let name = name.replace(['\r', '\n'], " ");
                        let active = row == selected;
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), ROW_HEIGHT),
                            egui::Sense::click(),
                        );
                        if active {
                            chrome::accent(ui.painter(), rect);
                        } else if response.hovered() || response.has_focus() {
                            ui.painter().rect_filled(rect, 0, chrome::colors(ui).line);
                        } else if mark.is_none() {
                            ui.painter().rect_filled(rect, 0, chrome::CANVAS);
                        }
                        let icon_center = egui::pos2(rect.left() + 25.0, rect.center().y);
                        if let Some(mark) = mark {
                            if let Some(texture) = url.and_then(|url| {
                                self.thumbnail(ui.ctx(), url, mark, None, false, false)
                            }) {
                                let size = texture.size_vec2();
                                let fit = (36.0 / size.x).min(24.0 / size.y);
                                egui::Image::from_texture((texture.id(), size * fit)).paint_at(
                                    ui,
                                    egui::Rect::from_center_size(icon_center, size * fit),
                                );
                            }
                        } else {
                            let edge = egui::Stroke::new(1.0_f32, chrome::colors(ui).line);
                            ui.painter().hline(rect.x_range(), rect.top(), edge);
                            ui.painter().hline(rect.x_range(), rect.bottom(), edge);
                            if let Some(icon) = &model_icon {
                                icon.paint_at(
                                    ui,
                                    egui::Rect::from_center_size(icon_center, vec2(22.0, 22.0)),
                                );
                            }
                        }
                        let color = if !ui.is_enabled() || mark.is_some_and(|mark| !mark.visible) {
                            chrome::colors(ui).muted
                        } else {
                            chrome::colors(ui).ink
                        };
                        let label = RichText::new(&name);
                        let label = if mark.is_none() {
                            label.strong()
                        } else {
                            label
                        };
                        let galley = egui::WidgetText::from(label).into_galley(
                            ui,
                            Some(egui::TextWrapMode::Truncate),
                            (rect.width() - 60.0).max(1.0),
                            egui::TextStyle::Button,
                        );
                        let at =
                            egui::pos2(rect.left() + 51.0, rect.center().y - galley.size().y * 0.5);
                        ui.painter().galley(at, galley, color);
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                ui.is_enabled(),
                                active,
                                &name,
                            )
                        });
                        let response =
                            response.on_hover_text(if mark.is_some() { &name } else { model_help });
                        if response.clicked() {
                            picked = Some(row);
                        }
                    }
                });
            });
        picked
    }

    fn thumbnail(
        &mut self,
        ctx: &Context,
        endpoint: &str,
        mark: &Watermark,
        preset: Option<&str>,
        mask: bool,
        repeat: bool,
    ) -> Option<&egui::TextureHandle> {
        let thumbnail = self
            .thumbnails
            .entry(mark.image_key.clone())
            .or_insert_with(|| {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(png) = &mark.png {
                    return Thumbnail::Ready(native::thumbnail(png));
                }
                if endpoint.is_empty() {
                    return Thumbnail::Ready(None);
                }
                let (sender, receiver) = mpsc::channel();
                let ctx = ctx.clone();
                let separator = if endpoint.contains('?') { '&' } else { '?' };
                let mut url = format!("{endpoint}{separator}id={}", urlencoding::encode(&mark.id));
                if let Some(preset) = preset {
                    url.push_str("&style=");
                    url.push_str(&urlencoding::encode(preset));
                }
                api::fetch(Request::get(url), move |result| {
                    if sender.send(result).is_ok() {
                        ctx.request_repaint();
                    }
                });
                Thumbnail::Loading(receiver)
            });
        if let Thumbnail::Loading(result) = thumbnail {
            let image = match result.try_recv() {
                Ok(Ok(bytes)) => {
                    decode_surface_png(&bytes)
                        .ok()
                        .map(|(size, rgba)| ThumbnailImage {
                            size: size.map(|n| n as usize),
                            rgba,
                            textures: Default::default(),
                        })
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                _ => None,
            };
            *thumbnail = Thumbnail::Ready(image);
        }
        match thumbnail {
            Thumbnail::Ready(image) => image
                .as_mut()
                .map(|image| image.texture(ctx, &mark.image_key, mask, repeat)),
            Thumbnail::Loading(_) => None,
        }
    }
}

fn stack(watermarks: &[Watermark]) -> Vec<Option<&Watermark>> {
    watermarks
        .iter()
        .filter(|mark| mark.layer == WatermarkLayer::Foreground)
        .map(Some)
        .chain([None])
        .chain(
            watermarks
                .iter()
                .filter(|mark| mark.layer == WatermarkLayer::Background)
                .map(Some),
        )
        .collect()
}

fn stack_row(rows: &[Option<&Watermark>], selected: Option<&str>) -> Option<usize> {
    rows.iter()
        .position(|mark| mark.map(|mark| mark.id.as_str()) == selected)
}

fn choice<T: Copy + PartialEq, const N: usize>(
    ui: &mut Ui,
    title: &str,
    value: &mut T,
    options: [(T, &str); N],
) {
    let selected = options
        .iter()
        .find(|(option, _)| option == value)
        .map_or("", |(_, label)| *label);
    style_field(ui, title, 132.0, |ui, label| {
        chrome::combo_box(title)
            .width(ui.available_width().min(180.0))
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (option, label) in options {
                    chrome::combo_option(ui, value, option, label);
                }
            })
            .response
            .labelled_by(label);
    });
}

fn ended(response: &egui::Response) -> bool {
    response.drag_stopped()
        || response.lost_focus()
        || response.changed() && !response.is_pointer_button_down_on()
}

fn record<T: PartialEq + Serialize>(
    patch: &mut Map<String, Value>,
    field: &str,
    value: &T,
    original: &T,
) {
    if value != original {
        patch.insert(field.into(), json!(value));
    }
}
