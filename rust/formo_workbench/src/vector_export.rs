use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, ColorImage, Context, TextureHandle, Vec2};
use serde_json::{Value, json};

use super::Workbench;
use crate::{api, chrome, viewport::HomeCamera};

type Artifact = Result<Vec<u8>, String>;

pub(super) struct VectorExport {
    file: &'static str,
    camera: HomeCamera,
    width: f32,
    height: f32,
    scene: Option<String>,
    faces: &'static str,
    paper: &'static str,
    scale: f64,
    size: [f64; 2],
    axes: bool,
    shade: bool,
    shadows: bool,
    preview: Option<(Value, Vec<u8>, TextureHandle)>,
    requested_preview: Option<Value>,
    pending: bool,
    notice: Option<String>,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

enum Reply {
    Preview(Value, Artifact),
    Exported(Result<bool, String>),
}

impl VectorExport {
    fn options(&self) -> Value {
        let paper = match self.paper {
            "custom" => json!(self.size),
            "a3" => json!([420.0, 297.0]),
            "a4" => json!([210.0, 297.0]),
            "screen" => json!("screen"),
            _ => json!("fit"),
        };
        json!({
            "format": self.file, "camera": self.camera,
            "width": self.width, "height": self.height, "view": self.scene,
            "faces": self.faces, "paper": paper, "scale": self.scale,
            "axes": self.axes, "shade": self.shade, "shadows": self.shadows,
        })
    }
}

impl Workbench {
    pub(super) fn open_vector_export(&mut self, file: &'static str, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        let [width, height] = self.viewport.camera_viewport_size();
        self.vector_export = Some(VectorExport {
            file,
            camera: self.viewport.camera_pose(),
            width,
            height,
            scene: None,
            faces: "materials",
            paper: "a3",
            scale: 100.0,
            size: [297.0, 210.0],
            axes: false,
            shade: true,
            shadows: false,
            preview: None,
            requested_preview: None,
            pending: false,
            notice: None,
            tx,
            rx,
        });
        if file == "svg"
            && let Some(mut dialog) = self.vector_export.take()
        {
            self.vector_request(ctx, &mut dialog, false);
            self.vector_export = Some(dialog);
        }
    }

    fn vector_request(&self, ctx: &Context, dialog: &mut VectorExport, save: bool) {
        let Some(endpoint) = self.session_url("export-vector") else {
            return;
        };
        let options = dialog.options();
        if !save {
            dialog.requested_preview = Some(options.clone());
        }
        let name = std::path::Path::new(&self.document_name)
            .with_extension(dialog.file)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("FORMO")
            .to_owned();
        let file = dialog.file;
        let send = {
            let tx = dialog.tx.clone();
            let ctx = ctx.clone();
            move |message| {
                if tx.send(message).is_ok() {
                    ctx.request_repaint();
                }
            }
        };
        let handle = {
            let protected = self.export_protected_paths();
            let options = options.clone();
            move |result: Artifact| {
                if save {
                    match result {
                        Ok(bytes) => api::save_artifact(
                            name,
                            None,
                            if file == "svg" { "SVG" } else { "DXF" },
                            file,
                            bytes,
                            protected,
                            move |result| send(Reply::Exported(result.map(|path| path.is_some()))),
                        ),
                        Err(error) => send(Reply::Exported(Err(error))),
                    }
                } else {
                    send(Reply::Preview(options, result));
                }
            }
        };
        dialog.pending = true;
        dialog.notice = None;
        if save
            && let Some((before, bytes, _)) = &dialog.preview
            && before == &options
        {
            handle(Ok(bytes.clone()));
            return;
        }
        api::fetch(api::json_request(endpoint, options), handle);
    }

    pub(super) fn vector_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.vector_export.take() else {
            return;
        };
        while let Ok(reply) = dialog.rx.try_recv() {
            dialog.pending = false;
            match reply {
                Reply::Preview(args, result) => match result.and_then(|bytes| {
                    let image = svg_preview(&bytes)?;
                    Ok((
                        args,
                        bytes,
                        ctx.load_texture("vector-export", image, egui::TextureOptions::LINEAR),
                    ))
                }) {
                    Ok(preview) => dialog.preview = Some(preview),
                    Err(error) => dialog.notice = Some(error),
                },
                Reply::Exported(Ok(saved)) => {
                    if saved {
                        dialog.notice = Some(self.t("Export complete.", "导出完成。").to_owned());
                    }
                }
                Reply::Exported(Err(error)) => dialog.notice = Some(error),
            }
        }
        let mut refresh = false;
        let mut save = false;
        let mut cancel = false;
        let svg = dialog.file == "svg";
        let width = chrome::dialog_width(ctx, if svg { 898.0 } else { 430.0 });
        let response = chrome::modal(ctx, "vector-export", |ui| {
            ui.set_width(width);
            chrome::dialog_title(
                ui,
                if svg {
                    self.t("Export View as SVG", "导出视图为 SVG")
                } else {
                    self.t("Export View as DXF", "导出视图为 DXF")
                },
            );
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 157.0).max(154.0))
                .show(ui, |ui| {
                    if svg && width >= 650.0 {
                        ui.horizontal_top(|ui| {
                            let preview_width = width * 0.54;
                            refresh = ui
                                .allocate_ui_with_layout(
                                    Vec2::new(preview_width, 284.0),
                                    egui::Layout::top_down(egui::Align::Min),
                                    |ui| {
                                        ui.set_width(preview_width);
                                        self.vector_preview_panel(ui, &dialog, preview_width, 284.0)
                                    },
                                )
                                .inner;
                            ui.add_space(16.0);
                            ui.vertical(|ui| {
                                ui.set_width((width - preview_width - 28.0).max(260.0));
                                self.vector_fields(ui, &mut dialog, true);
                            });
                        });
                    } else {
                        self.vector_fields(ui, &mut dialog, svg);
                        if svg {
                            refresh = self.vector_preview_panel(ui, &dialog, width, 170.0);
                        }
                    }
                    if let Some(notice) = &dialog.notice {
                        ui.label(notice);
                    }
                    if dialog.pending {
                        ui.spinner();
                    }
                });
            chrome::dialog_actions(ui, |ui| {
                save = ui
                    .add_enabled(
                        !dialog.pending,
                        chrome::dialog_primary(self.t("Export", "导出")),
                    )
                    .clicked();
                cancel = ui
                    .add(chrome::dialog_secondary(self.t("Close", "关闭")))
                    .clicked();
            });
        });
        if !cancel && !response.should_close() {
            let changed = svg
                && !ctx.input(|i| i.pointer.primary_down())
                && dialog.requested_preview.as_ref() != Some(&dialog.options());
            if (refresh || save || changed) && !dialog.pending {
                self.vector_request(ctx, &mut dialog, save);
            }
            self.vector_export = Some(dialog);
        }
    }

    fn vector_fields(&self, ui: &mut egui::Ui, dialog: &mut VectorExport, svg: bool) {
        ui.label(egui::RichText::new(self.t("Output", "输出")).strong());
        let current = self.t("Active viewport", "活动视口");
        let source = dialog
            .scene
            .as_ref()
            .and_then(|id| self.views.iter().find(|view| &view.id == id))
            .map_or(current, |view| view.name.as_str());
        super::inspector::field_row(ui, self.t("Source view", "来源视图"), |ui| {
            chrome::combo_box("vector-source")
                .selected_text(source)
                .show_ui(ui, |ui| {
                    chrome::combo_option(ui, &mut dialog.scene, None, current);
                    for view in &self.views {
                        chrome::combo_option(ui, &mut dialog.scene, Some(view.id.clone()), &view.name);
                    }
                });
        });
        if svg {
            super::inspector::field_row(ui, self.t("Faces", "面样式"), |ui| {
                chrome::combo_box("vector-faces")
                    .selected_text(self.vector_face_label(dialog.faces))
                    .show_ui(ui, |ui| {
                        for option in ["lines", "materials", "unpainted"] {
                            chrome::combo_option(
                                ui,
                                &mut dialog.faces,
                                option,
                                self.vector_face_label(option),
                            );
                        }
                    });
            });
            super::inspector::field_row(ui, self.t("Paper", "画幅"), |ui| {
                chrome::combo_box("vector-paper")
                    .selected_text(self.vector_paper_label(dialog.paper))
                    .show_ui(ui, |ui| {
                        for option in ["a3", "a4", "fit", "screen", "custom"] {
                            chrome::combo_option(
                                ui,
                                &mut dialog.paper,
                                option,
                                self.vector_paper_label(option),
                            );
                        }
                    });
            });
            if dialog.paper != "screen" {
                super::inspector::field_row(ui, self.t("Scale", "比例"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut dialog.scale)
                            .range(1.0..=10000.0)
                            .prefix("1 : "),
                    );
                });
            }
            if dialog.paper == "custom" {
                ui.horizontal(|ui| {
                    ui.label(self.t("Width × height", "宽 × 高"));
                    for value in &mut dialog.size {
                        ui.add(
                            egui::DragValue::new(value)
                                .range(10.0..=5000.0)
                                .suffix(" mm"),
                        );
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut dialog.axes, self.t("Axes", "轴线"));
                ui.add_enabled_ui(dialog.faces != "lines", |ui| {
                    ui.checkbox(
                        &mut dialog.shade,
                        self.t("Directional shading", "按方向明暗"),
                    );
                    ui.checkbox(&mut dialog.shadows, self.t("Sun shadows", "太阳阴影"));
                });
            });
        }
    }

    fn vector_preview_panel(
        &self,
        ui: &mut egui::Ui,
        dialog: &VectorExport,
        width: f32,
        height: f32,
    ) -> bool {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0, egui::Color32::WHITE);
        ui.painter()
            .rect_stroke(rect, 0, (1.0_f32, chrome::colors(ui).line), egui::StrokeKind::Inside);
        if let Some((args, _, image)) = &dialog.preview
            && args == &dialog.options()
        {
            let fit = image.size_vec2();
            let size = fit * ((width - 12.0) / fit.x).min((height - 12.0) / fit.y);
            ui.painter().image(
                image.id(),
                egui::Rect::from_center_size(rect.center(), size),
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        ui.add_enabled(
            !dialog.pending && !ui.input(|i| i.pointer.primary_down()),
            egui::Button::new(self.t("Update preview", "更新预览")),
        )
        .clicked()
    }

    fn vector_face_label(&self, option: &str) -> &'static str {
        match option {
            "materials" => self.t("Materials and textures", "材质与贴图"),
            "unpainted" => self.t("Unpainted faces", "无材质面"),
            _ => self.t("Lines only", "仅线条"),
        }
    }

    fn vector_paper_label(&self, option: &str) -> &'static str {
        match option {
            "a3" => self.t("A3 Landscape", "A3 横向"),
            "a4" => self.t("A4 Portrait", "A4 纵向"),
            "custom" => self.t("Custom size", "自定义画幅"),
            "screen" => self.t("Viewport size", "视口尺寸"),
            _ => self.t("At model scale", "按模型比例"),
        }
    }
}

fn svg_preview(bytes: &[u8]) -> Result<ColorImage, String> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default())
        .map_err(|e| e.to_string())?;
    let size = Vec2::new(tree.size().width(), tree.size().height());
    let scale = (768.0 / size.x).min(384.0 / size.y);
    let (width, height) = (
        (size.x * scale).ceil() as u32,
        (size.y * scale).ceil() as u32,
    );
    let mut pixels = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or("Could not allocate the SVG preview.")?;
    pixels.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(ColorImage::from_rgba_premultiplied(
        [width as usize, height as usize],
        pixels.data(),
    ))
}
