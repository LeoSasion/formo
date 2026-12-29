//! Native BIM classification, live quantities and document exports.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
};

use eframe::egui::{self, Color32, Context, FontId, RichText, Ui, Vec2};
use serde::Deserialize;
use serde_json::json;

use crate::{
    api::{self, Request, Update},
    chrome::{self, INK},
};

use super::Workbench;

#[derive(Deserialize)]
struct Tag {
    #[serde(rename = "class")]
    class_name: String,
    name: String,
}

#[derive(Clone, Deserialize)]
struct Quantity {
    id: String,
    name: String,
    #[serde(rename = "class")]
    class_name: String,
    area_label: String,
    volume_label: String,
    targets: Vec<String>,
}

#[derive(Deserialize)]
struct Takeoff {
    classes: Vec<String>,
    objects: Vec<Quantity>,
    tags: HashMap<String, Tag>,
}

enum BimEvent {
    Takeoff(u64, Result<Takeoff, String>),
    Saved(Result<Option<PathBuf>, String>),
}

pub(super) struct Bim {
    data: Option<Takeoff>,
    revision: u64,
    requested: Option<u64>,
    loading: bool,
    events: (mpsc::Sender<BimEvent>, mpsc::Receiver<BimEvent>),
    selection: Vec<String>,
    class_name: String,
    name: String,
    exporting: bool,
    notice: Option<String>,
}

impl Default for Bim {
    fn default() -> Self {
        Self {
            data: None,
            revision: 0,
            requested: None,
            loading: false,
            events: mpsc::channel(),
            selection: Vec::new(),
            class_name: "IfcWall".into(),
            name: String::new(),
            exporting: false,
            notice: None,
        }
    }
}

impl Workbench {
    pub(super) fn invalidate_bim(&mut self) {
        self.bim.revision = self.bim.revision.wrapping_add(1);
    }

    fn request_bim(&mut self, ctx: &Context) {
        if self.bim.loading || self.bim.requested == Some(self.bim.revision) {
            return;
        }
        let Some(url) = self.session_url("bim") else {
            return;
        };
        let revision = self.bim.revision;
        self.bim.requested = Some(revision);
        self.bim.loading = true;
        self.bim.data = None;
        let send = self.bim.events.0.clone();
        let ctx = ctx.clone();
        api::fetch(Request::get(url), move |response| {
            let result = response
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            let _ = send.send(BimEvent::Takeoff(revision, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll_bim(&mut self, _ctx: &Context) {
        while let Ok(event) = self.bim.events.1.try_recv() {
            match event {
                BimEvent::Takeoff(revision, result) => {
                    self.bim.loading = false;
                    if revision == self.bim.revision {
                        match result {
                            Ok(takeoff) => self.bim.data = Some(takeoff),
                            Err(error) => self.error = Some(error),
                        }
                    }
                }
                BimEvent::Saved(result) => {
                    self.bim.exporting = false;
                    match result {
                        Ok(Some(path)) => {
                            self.bim.notice = Some(format!(
                                "{} {}",
                                self.t("Exported", "已导出"),
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ))
                        }
                        Ok(None) => {}
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        }
    }

    fn pick_bim(&mut self, ctx: &Context, row: &Quantity) {
        if !row.targets.is_empty() {
            let selected: Vec<_> = row
                .targets
                .iter()
                .filter(|id| {
                    self.objects
                        .iter()
                        .any(|obj| &obj.id == *id && obj.editable)
                })
                .cloned()
                .collect();
            if !selected.is_empty() {
                self.set_tool(super::Tool::Select);
                self.selected = selected;
                self.focused_object = None;
                return;
            }
        }
        self.command(
            ctx,
            json!({"op":"bim_select", "id":row.id}),
            Update::Selection,
        );
    }

    fn export_bim(&mut self, ctx: &Context, format: &'static str) {
        let Some(url) = self.session_url(&format!("bim-export?format={format}")) else {
            return;
        };
        self.bim.exporting = true;
        self.bim.notice = None;
        let title = Path::new(&self.document_name)
            .with_extension(format)
            .to_string_lossy()
            .into_owned();
        let description = if format == "ifc" { "IFC" } else { "CSV" };
        let ctx = ctx.clone();
        let send = self.bim.events.0.clone();
        let protected = self.export_protected_paths();
        api::fetch(Request::get(url), move |data| {
            let finish = move |result| {
                let _ = send.send(BimEvent::Saved(result));
                ctx.request_repaint();
            };
            match data {
                Ok(bytes) => api::save_artifact(title, None, description, format, bytes, protected, finish),
                Err(error) => finish(Err(error)),
            }
        });
    }

    pub(super) fn bim_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("BIM").font(FontId::new(19.0, chrome::heading_family())));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(self.t("Project & Delivery…", "项目与交付…")).clicked() {
                self.open_bim_delivery(ui.ctx(), false);
            }
            if ui.button(self.t("Türkiye Object Data…", "Türkiye 对象资料…")).clicked() {
                self.open_bim_delivery(ui.ctx(), true);
            }
        });
        self.request_bim(ui.ctx());
        let fresh = self.bim.requested == Some(self.bim.revision) && self.bim.data.is_some();
        let ids: Vec<String> = self
            .selected
            .iter()
            .filter(|id| {
                self.objects.iter().any(|obj| {
                    &obj.id == *id
                        && obj.editable
                        && matches!(obj.kind.as_str(), "face" | "group" | "component")
                })
            })
            .cloned()
            .collect();
        let names: Vec<_> = ids
            .iter()
            .filter_map(|id| {
                self.objects
                    .iter()
                    .find(|obj| &obj.id == id)
                    .map(|obj| obj.name.clone())
            })
            .collect();
        if fresh && ids != self.bim.selection {
            let tag = self.bim.data.as_ref().and_then(|data| {
                ids.first().and_then(|id| data.tags.get(id)).filter(|tag| {
                    ids.iter().all(|id| {
                        data.tags.get(id).is_some_and(|other| {
                            tag.class_name == other.class_name && tag.name == other.name
                        })
                    })
                })
            });
            if let Some(tag) = tag {
                self.bim.class_name = tag.class_name.clone();
                self.bim.name = tag.name.clone();
            } else {
                self.bim.name = if names.len() == 1 {
                    names[0].clone()
                } else {
                    String::new()
                };
            }
            self.bim.selection = ids.clone();
        }
        let tagged = fresh
            && self
                .bim
                .data
                .as_ref()
                .is_some_and(|data| ids.iter().any(|id| data.tags.contains_key(id)));
        let can_edit = !self.busy && fresh && !ids.is_empty();
        self.bim_classification(ui, &ids, &names, can_edit, tagged);
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(7.0);
        self.bim_quantities(ui, fresh);
    }

    fn bim_classification(
        &mut self,
        ui: &mut Ui,
        ids: &[String],
        names: &[String],
        can_edit: bool,
        tagged: bool,
    ) {
        ui.label(
            RichText::new(self.t("Classification", "构件分类"))
                .strong()
                .size(17.0),
        );
        let language = self.chinese;
        let selection = match names.len() {
            0 => self
                .t("Select faces or groups", "请选择面或群组")
                .to_owned(),
            1 => names[0].clone(),
            n => format!("{n} {}", self.t("selected", "个选中对象")),
        };
        let labels = [
            self.t("Selection", "选区"),
            self.t("Class", "类别"),
            self.t("Name", "名称"),
        ];
        let field_width = (ui.available_width() - 90.0).max(90.0);
        egui::Grid::new("bim classification")
            .num_columns(2)
            .spacing(Vec2::new(8.0, 8.0))
            .show(ui, |ui| {
                ui.label(labels[0]);
                ui.add(egui::Label::new(selection).truncate());
                ui.end_row();
                ui.label(labels[1]);
                let current = class_title(&self.bim.class_name, language);
                chrome::combo_box("IFC classes")
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        if let Some(data) = &self.bim.data {
                            for class_name in &data.classes {
                                chrome::combo_option(
                                    ui,
                                    &mut self.bim.class_name,
                                    class_name.clone(),
                                    class_title(class_name, language),
                                );
                            }
                        }
                    });
                ui.end_row();
                ui.label(labels[2]);
                ui.add(
                    egui::TextEdit::singleline(&mut self.bim.name)
                        .char_limit(160)
                        .desired_width(field_width),
                );
                ui.end_row();
            });
        ui.add_space(8.0);
        let ctx = ui.ctx().clone();
        ui.columns(2, |columns| {
            let sizes = [columns[0].available_width(), columns[1].available_width()];
            let label = RichText::new(self.t("Tag Selection", "标记选区")).color(Color32::WHITE);
            if columns[0].add_enabled(can_edit, egui::Button::new(label).fill(INK).min_size(Vec2::new(sizes[0], 32.0))).clicked() {
                self.edit(&ctx, json!({"op":"bim_tag", "ids":ids,"class":self.bim.class_name,"name":self.bim.name}));
            }
            if columns[1].add_enabled(can_edit && tagged, egui::Button::new(self.t("Remove Tag", "移除标记")).min_size(Vec2::new(sizes[1], 32.0))).clicked() {
                self.edit(&ctx, json!({"op":"bim_untag", "ids":ids}));
            }
        });
    }

    fn bim_quantities(&mut self, ui: &mut Ui, fresh: bool) {
        ui.label(
            RichText::new(self.t("Quantities", "工程量"))
                .strong()
                .size(17.0),
        );
        ui.add_space(5.0);
        let rows = self
            .bim
            .data
            .as_ref()
            .map_or(&[][..], |data| data.objects.as_slice());
        let has_rows = !rows.is_empty();
        let mut clicked = None;
        let headings = [
            self.t("Name", "名称"),
            self.t("Area", "面积"),
            self.t("Volume", "体积"),
        ];
        let mut widths = [105.0_f32, 90.0, 90.0];
        for values in std::iter::once(headings).chain(
            rows.iter()
                .map(|row| [row.name.as_str(), &row.area_label, &row.volume_label]),
        ) {
            for (width, value) in widths.iter_mut().zip(values) {
                let text =
                    ui.painter()
                        .layout_no_wrap(value.to_owned(), FontId::proportional(16.0), chrome::colors(ui).ink);
                *width = width.max(text.size().x + 16.0);
            }
        }
        widths[0] += (ui.available_width() - widths.iter().sum::<f32>()).max(0.0);
        egui::ScrollArea::horizontal()
            .id_salt("bim-quantities-width")
            .show(ui, |ui| {
                quantity_row(ui, headings, widths, false, false);
                for row in rows {
                    let active = row.targets.iter().any(|id| self.selected.contains(id));
                    let response = quantity_row(
                        ui,
                        [&row.name, &row.area_label, &row.volume_label],
                        widths,
                        active,
                        fresh && !self.busy,
                    );
                    if response
                        .on_hover_text(class_title(&row.class_name, self.chinese))
                        .clicked()
                    {
                        clicked = Some(row.clone());
                    }
                }
            });
        if !has_rows && self.bim.loading {
            ui.spinner();
        } else if !has_rows && fresh {
            ui.label(
                RichText::new(self.t("No classified geometry", "没有已分类的几何")).color(chrome::colors(ui).muted),
            );
        }
        if let Some(row) = clicked {
            self.pick_bim(ui.ctx(), &row);
        }
        ui.add_space(9.0);
        let enabled = fresh && !self.busy && has_rows && !self.bim.exporting;
        let ctx = ui.ctx().clone();
        ui.columns(2, |columns| {
            let sizes = [columns[0].available_width(), columns[1].available_width()];
            if columns[0]
                .add_enabled(
                    enabled,
                    egui::Button::new(self.t("Export CSV", "导出工程量 CSV"))
                        .min_size(Vec2::new(sizes[0], 32.0)),
                )
                .clicked()
            {
                self.export_bim(&ctx, "csv");
            }
            let label = RichText::new(self.t("Export IFC", "导出 IFC")).color(Color32::WHITE);
            if columns[1]
                .add_enabled(
                    enabled,
                    egui::Button::new(label)
                        .fill(INK)
                        .min_size(Vec2::new(sizes[1], 32.0)),
                )
                .clicked()
            {
                self.export_bim(&ctx, "ifc");
            }
        });
        if let Some(notice) = &self.bim.notice {
            ui.label(RichText::new(notice).color(chrome::colors(ui).muted));
        }
    }
}

fn quantity_row(
    ui: &mut Ui,
    values: [&str; 3],
    widths: [f32; 3],
    active: bool,
    clickable: bool,
) -> egui::Response {
    let sense = if clickable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(widths.iter().sum(), 34.0), sense);
    chrome::paint_control(ui, &response, rect, active);
    let painter = ui.painter();
    painter.hline(
        rect.x_range(),
        rect.bottom(),
        egui::Stroke::new(1.0_f32, chrome::colors(ui).line),
    );
    let mut left = rect.left();
    for (index, (value, width)) in values.into_iter().zip(widths).enumerate() {
        let (x, alignment) = if index == 0 {
            (left + 8.0, egui::Align2::LEFT_CENTER)
        } else {
            (left + width - 8.0, egui::Align2::RIGHT_CENTER)
        };
        painter.text(
            egui::pos2(x, rect.center().y),
            alignment,
            value,
            FontId::proportional(16.0),
            chrome::colors(ui).ink,
        );
        left += width;
    }
    if clickable {
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                true,
                active,
                values.join(" "),
            )
        });
    }
    if clickable {
        response.on_hover_text(values.join("   "))
    } else {
        response
    }
}

fn class_title(code: &str, chinese: bool) -> String {
    let translated = if chinese {
        match code {
            "IfcWall" => "墙体",
            "IfcSlab" => "楼板",
            "IfcColumn" => "柱",
            "IfcBeam" => "梁",
            "IfcFooting" => "基础",
            "IfcRoof" => "屋顶",
            "IfcStair" => "楼梯",
            "IfcRamp" => "坡道",
            "IfcDoor" => "门",
            "IfcWindow" => "窗",
            "IfcRailing" => "栏杆",
            "IfcCovering" => "饰面",
            "IfcPile" => "桩",
            "IfcMember" => "构件",
            "IfcSpace" => "空间",
            "IfcReinforcingBar" => "钢筋",
            _ => "",
        }
    } else {
        code.trim_start_matches("Ifc")
    };
    if translated.is_empty() {
        code.to_owned()
    } else {
        format!("{code} · {translated}")
    }
}
