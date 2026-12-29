use std::{path::PathBuf, sync::mpsc};

use eframe::egui::{self, Align, Context, Layout, Rect, RichText, Sense, Ui, Vec2};
use serde::Deserialize;
use serde_json::json;

use super::Workbench;
use crate::{
    api,
    chrome,
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Page {
    #[default]
    Geometry,
    Materials,
    Bim,
    Location,
}

#[derive(Deserialize)]
struct Geometry {
    total_verts: usize,
    total_edges: usize,
    total_faces: usize,
    tri_count: usize,
    loose_verts: usize,
    loose_edges: usize,
    loose_faces: usize,
    classic_groups: usize,
    instances: usize,
    group_verts: usize,
    group_edges: usize,
    group_faces: usize,
    dims_count: usize,
    text_count: usize,
    guides_count: usize,
    saved_views_count: usize,
    geo_paths_count: usize,
    bbox: Bounds,
}

#[derive(Deserialize)]
struct Bounds {
    width: f64,
    depth: f64,
    height: f64,
}

#[derive(Deserialize)]
struct Material {
    label: String,
    faces: usize,
    area_label: String,
}

#[derive(Deserialize)]
struct Layer {
    name: String,
    visible: bool,
    locked: bool,
}

#[derive(Deserialize)]
struct BimObject {
    #[serde(rename = "class")]
    class_name: String,
    name: String,
    area_label: String,
    volume_label: Option<String>,
}

#[derive(Deserialize)]
struct Location {
    lat: f64,
    lon: f64,
    alt: f64,
    zone: u8,
    northern: bool,
    east: f64,
    north: f64,
    north_deg: f64,
}

#[derive(Deserialize)]
struct Report {
    geometry: Geometry,
    materials: Vec<Material>,
    layers: Vec<Layer>,
    bim: Vec<BimObject>,
    location: Option<Location>,
    #[cfg(not(target_arch = "wasm32"))]
    location_anchored: bool,
    materials_csv: String,
}

enum Reply {
    Loaded(u64, Result<Report, String>),
    Saved(Result<Option<PathBuf>, String>),
}

pub(super) struct ModelInfo {
    open: bool,
    page: Page,
    loading: bool,
    saving: bool,
    serial: u64,
    report: Option<Result<Report, String>>,
    events: (mpsc::Sender<Reply>, mpsc::Receiver<Reply>),
}

impl Default for ModelInfo {
    fn default() -> Self {
        Self {
            open: false,
            page: Page::Geometry,
            loading: false,
            saving: false,
            serial: 0,
            report: None,
            events: mpsc::channel(),
        }
    }
}

impl Workbench {
    pub(super) fn open_model_info(&mut self) {
        self.model_info.serial = self.model_info.serial.wrapping_add(1);
        self.model_info.open = true;
        self.model_info.report = None;
        self.model_info.loading = false;
    }

    pub(super) fn model_info_modal(&self) -> bool {
        self.model_info.open
    }

    fn request_model_info(&mut self, ctx: &Context) {
        if self.busy || self.model_info.loading || self.model_info.report.is_some() {
            return;
        }
        let Some(url) = self.session_url("model-info") else {
            return;
        };
        self.model_info.loading = true;
        self.model_info.serial += 1;
        let serial = self.model_info.serial;
        let send = self.model_info.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |response| {
            let _ = send.send(Reply::Loaded(
                serial,
                response.and_then(super::delivery::decode),
            ));
            ctx.request_repaint();
        });
    }

    pub(super) fn model_info_dialog(&mut self, ctx: &Context) {
        while let Ok(reply) = self.model_info.events.1.try_recv() {
            match reply {
                Reply::Loaded(serial, data) if serial == self.model_info.serial => {
                    self.model_info.loading = false;
                    self.model_info.report = Some(data);
                }
                Reply::Saved(result) => {
                    self.model_info.saving = false;
                    if let Err(error) = result {
                        self.error = Some(error);
                    }
                }
                Reply::Loaded(..) => (),
            }
        }
        if !self.model_info.open {
            return;
        }
        self.request_model_info(ctx);
        let mut close = false;
        let mut save = false;
        #[cfg(not(target_arch = "wasm32"))]
        let (mut edit_position, mut clear_position) = (false, false);
        #[cfg(target_arch = "wasm32")]
        let (edit_position, clear_position) = (false, false);
        let response = chrome::modal(ctx, "model info", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 776.0));
            ui.horizontal(|ui| {
                ui.heading(self.t("Model info", "模型信息"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), true)
                        .clicked();
                });
            });
            ui.horizontal(|ui| {
                for (page, glyph, en, zh) in [
                    (Page::Geometry, "tree_cube", "Geometry", "几何"),
                    (
                        Page::Materials,
                        "paint",
                        "Materials and layers",
                        "材质与图层",
                    ),
                    (Page::Bim, "panel_bim", "BIM", "BIM"),
                    (Page::Location, "north", "Location", "位置"),
                ] {
                    let label = self.t(en, zh);
                    let active = self.model_info.page == page;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, label)
                    });
                    ui.painter().add(chrome::horizontal_control_background(&response, rect, active));
                    if let Some(icon) = self.icons.image(glyph, 20.0) {
                        icon.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(20.0)));
                    }
                    if chrome::sidebar_hint(response, label, true).clicked() {
                        self.model_info.page = page;
                    }
                }
            });
            let height = (ctx.content_rect().height() * 0.44).clamp(124.0, 330.0);
            let width = ui.available_width();
            egui::ScrollArea::both().max_height(height).show(ui, |ui| {
                ui.set_width(width);
                match &self.model_info.report {
                    Some(Ok(report)) => match self.model_info.page {
                        Page::Geometry => self.model_geometry(ui, &report.geometry),
                        Page::Materials => self.model_materials(ui, report),
                        Page::Bim => self.model_bim(ui, &report.bim),
                        Page::Location => {
                            self.model_location(ui, report.location.as_ref());
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let enabled = !report.location_anchored && !self.busy;
                                ui.horizontal(|ui| {
                                    edit_position = ui.add_enabled(enabled, egui::Button::new(self.t("Set location…", "设置位置…"))).clicked();
                                    clear_position = ui.add_enabled(enabled && report.location.is_some(), egui::Button::new(self.t("Clear location", "清除位置"))).clicked();
                                });
                                if report.location_anchored {
                                    ui.label(RichText::new(self.t("The location anchors survey data. Adjust it in the Site panel.", "此位置固定了测量数据，请在场地面板调整。")).color(chrome::colors(ui).muted));
                                }
                            }
                        }
                    },
                    Some(Err(error)) => { ui.colored_label(chrome::colors(ui).marker, error); }
                    None => { ui.spinner(); }
                }
            });
            chrome::dialog_footer(ui, |ui| {
                close |= ui
                    .add(chrome::dialog_primary(self.t("Close", "关闭")))
                    .clicked();
                let enabled = !self.model_info.saving
                    && self.model_info.report.as_ref().is_some_and(|report| {
                        report
                            .as_ref()
                            .is_ok_and(|report| !report.materials.is_empty())
                    });
                if self.model_info.page == Page::Materials {
                    save = ui
                        .add_enabled(
                            enabled,
                            chrome::dialog_secondary(
                                self.t("Export materials CSV", "导出材质 CSV"),
                            ),
                        )
                        .clicked();
                }
            });
        });
        if save {
            self.export_model_materials(ctx);
        }
        if clear_position {
            self.model_info.report = None;
            self.edit(ctx, json!({"op":"model_info_clear_location"}));
        }
        if edit_position {
            #[cfg(not(target_arch = "wasm32"))]
            self.open_site(super::site::Purpose::Location);
        }
        if close || edit_position || response.should_close() {
            self.model_info.open = false;
        }
    }

    fn export_model_materials(&mut self, ctx: &Context) {
        let Some(Ok(report)) = &self.model_info.report else {
            return;
        };
        self.model_info.saving = true;
        let send = self.model_info.events.0.clone();
        let ctx = ctx.clone();
        api::save_artifact(
            "materials.csv".into(),
            None,
            "CSV",
            "csv",
            report.materials_csv.as_bytes().to_vec(),
            self.export_protected_paths(),
            move |result| {
                let _ = send.send(Reply::Saved(result));
                ctx.request_repaint();
            },
        );
    }

    fn model_geometry(&self, ui: &mut Ui, geometry: &Geometry) {
        let length = &self.units.document.length;
        ui.columns(2, |columns| {
            let [left, right] = columns else { return };
            for (caption, rows) in [
                (
                    self.t("Totals", "总计"),
                    [
                        (self.t("Vertices", "顶点"), geometry.total_verts),
                        (self.t("Edges", "边"), geometry.total_edges),
                        (self.t("Faces", "面"), geometry.total_faces),
                        (self.t("Triangles (est.)", "估算三角面"), geometry.tri_count),
                    ]
                    .into_iter()
                    .collect::<Vec<_>>(),
                ),
                (
                    self.t("Loose geometry", "散几何体"),
                    vec![
                        (self.t("Vertices", "顶点"), geometry.loose_verts),
                        (self.t("Edges", "边"), geometry.loose_edges),
                        (self.t("Faces", "面"), geometry.loose_faces),
                    ],
                ),
                (
                    self.t("Groups and components", "组与组件"),
                    vec![
                        (self.t("Classic groups", "普通组"), geometry.classic_groups),
                        (
                            self.t("Component instances", "组件实例"),
                            geometry.instances,
                        ),
                        (self.t("Group vertices", "组内顶点"), geometry.group_verts),
                        (self.t("Group edges", "组内边"), geometry.group_edges),
                        (self.t("Group faces", "组内面"), geometry.group_faces),
                    ],
                ),
            ] {
                left.label(RichText::new(caption).strong());
                table(
                    left,
                    caption,
                    None,
                    rows.into_iter()
                        .map(|(label, value)| [label.to_owned(), value.to_string()]),
                );
            }
            right.label(RichText::new(self.t("Bounding box", "包围盒")).strong());
            table(
                right,
                "model-bounds",
                None,
                [
                    [
                        self.t("Width (X)", "宽度 (X)").into(),
                        length.format(geometry.bbox.width),
                    ],
                    [
                        self.t("Depth (Y)", "深度 (Y)").into(),
                        length.format(geometry.bbox.depth),
                    ],
                    [
                        self.t("Height (Z)", "高度 (Z)").into(),
                        length.format(geometry.bbox.height),
                    ],
                ],
            );
            right.label(RichText::new(self.t("Annotations", "标注")).strong());
            table(
                right,
                "model-annotations",
                None,
                [
                    (self.t("Dimensions", "尺寸标注"), geometry.dims_count),
                    (self.t("Text labels", "文字标注"), geometry.text_count),
                    (self.t("Guides", "辅助线"), geometry.guides_count),
                    (self.t("Scenes", "场景"), geometry.saved_views_count),
                    (self.t("Geo paths", "地理路径"), geometry.geo_paths_count),
                ]
                .into_iter()
                .map(|(label, value)| [label.to_owned(), value.to_string()]),
            );
        });
    }

    fn model_materials(&self, ui: &mut Ui, report: &Report) {
        if ui.available_width() >= 560.0 {
            ui.columns(2, |columns| {
                self.model_material_table(&mut columns[0], &report.materials);
                self.model_layer_table(&mut columns[1], &report.layers);
            });
        } else {
            self.model_material_table(ui, &report.materials);
            ui.add_space(12.0);
            self.model_layer_table(ui, &report.layers);
        }
    }

    fn model_material_table(&self, ui: &mut Ui, materials: &[Material]) {
        ui.label(RichText::new(self.t("Material usage", "材质用量")).strong());
        if materials.is_empty() {
            ui.label(self.t("No materials in use.", "没有使用中的材质。"));
        }
        table(
            ui,
            "model-materials",
            Some([
                self.t("Material", "材质"),
                self.t("Faces", "面数"),
                self.t("Area", "面积"),
            ]),
            materials.iter().map(|item| {
                [
                    item.label.clone(),
                    item.faces.to_string(),
                    item.area_label.clone(),
                ]
            }),
        );
    }

    fn model_layer_table(&self, ui: &mut Ui, layers: &[Layer]) {
        let yes_no = |enabled| {
            if enabled {
                self.t("Yes", "是")
            } else {
                self.t("No", "否")
            }
        };
        ui.label(RichText::new(self.t("Layers", "图层")).strong());
        table(
            ui,
            "model-layers",
            Some([
                self.t("Name", "名称"),
                self.t("Visible", "可见"),
                self.t("Locked", "锁定"),
            ]),
            layers.iter().map(|item| {
                [
                    item.name.clone(),
                    yes_no(item.visible).into(),
                    yes_no(item.locked).into(),
                ]
            }),
        );
    }

    fn model_bim(&self, ui: &mut Ui, objects: &[BimObject]) {
        if objects.is_empty() {
            ui.label(self.t("No BIM objects.", "没有 BIM 对象。"));
        }
        table(
            ui,
            "model-bim",
            Some([
                self.t("Class", "分类"),
                self.t("Name", "名称"),
                self.t("Area", "面积"),
                self.t("Volume", "体积"),
            ]),
            objects.iter().map(|item| {
                [
                    item.class_name.clone(),
                    item.name.clone(),
                    item.area_label.clone(),
                    item.volume_label
                        .clone()
                        .unwrap_or_else(|| self.t("Not watertight", "非封闭").into()),
                ]
            }),
        );
    }

    fn model_location(&self, ui: &mut Ui, location: Option<&Location>) {
        let Some(location) = location else {
            ui.label(self.t("No model location set.", "尚未设置模型位置。"));
            return;
        };
        let hemi = if location.northern { "N" } else { "S" };
        table(
            ui,
            "model-location",
            None,
            [
                [
                    self.t("Latitude", "纬度").into(),
                    format!("{:.6}°", location.lat),
                ],
                [
                    self.t("Longitude", "经度").into(),
                    format!("{:.6}°", location.lon),
                ],
                [
                    self.t("Altitude", "海拔").into(),
                    format!("{:.2} m", location.alt),
                ],
                [
                    self.t("UTM zone", "UTM 分区").into(),
                    format!("{}{hemi}", location.zone),
                ],
                ["UTM E".into(), format!("{:.2} m", location.east)],
                ["UTM N".into(), format!("{:.2} m", location.north)],
                [
                    self.t("North", "北向").into(),
                    format!("{:.1}°", location.north_deg),
                ],
            ],
        );
    }
}

fn table<const N: usize>(
    ui: &mut Ui,
    id: &str,
    heading: Option<[&str; N]>,
    rows: impl IntoIterator<Item = [String; N]>,
) {
    egui::Grid::new(id)
        .num_columns(N)
        .spacing(Vec2::new(18.0, 9.0))
        .striped(true)
        .show(ui, |ui| {
            if let Some(labels) = heading {
                for label in labels {
                    ui.label(RichText::new(label).color(chrome::colors(ui).muted));
                }
                ui.end_row();
            }
            for row in rows {
                for value in row {
                    ui.add(egui::Label::new(value).extend());
                }
                ui.end_row();
            }
        });
}
