// SPDX-License-Identifier: GPL-3.0-or-later
//! Numeric entry inside the existing Structure inspector. All buttons submit
//! one revision-bound recipe, just like the viewport tools.
use super::Workbench;
use crate::{
    api::Update,
    native::building::{Draft, Part, Side},
};
use eframe::egui::{self, Ui};

pub(super) struct Inputs {
    parts: [Draft; 3],
    page: usize,
    edit: Option<EditInput>,
    dimension_gap: f64,
}

// A document revision includes its session. Never submit text left by
// another selection, tab, undo, or a reopened file with the same object ID.
struct EditInput {
    id: String,
    revision: String,
    height: f64,
    wall: Option<crate::native::building::Wall>,
}

impl Inputs {
    fn new(chinese: bool) -> Self {
        Self {
            parts: [Part::Slab, Part::Wall, Part::Columns].map(|p| Draft::new(p, chinese)),
            page: 0,
            edit: None,
            dimension_gap: 450.,
        }
    }
}

fn numbers(ui: &mut Ui, caption: &str, values: &mut [f64]) {
    ui.horizontal(|ui| {
        ui.label(caption);
        let count = values.len() as f32;
        let w = ((ui.available_width() + 4.) / count - 4.).clamp(44., 90.);
        for value in values {
            ui.add_sized(
                [w, 23.],
                egui::DragValue::new(value).speed(1.).max_decimals(4),
            );
        }
    });
}

fn field(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(ui.available_width())
                .char_limit(96),
        );
    });
}

impl Workbench {
    pub(super) fn native_building(&mut self, ui: &mut Ui) {
        let cn = self.chinese;
        let t = |en: &'static str, zh: &'static str| if cn { zh } else { en };
        let local = self.local_selection();
        let state = self.construction.get_or_insert_with(|| Inputs::new(cn));
        let mut submit = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4., 5.);
            ui.add_space(6.);
            egui::CollapsingHeader::new(t("Building · mm", "建筑构件 · 毫米"))
                .id_salt("native construction")
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (index, label) in [
                            t("Slab", "楼板"),
                            t("Wall", "墙体"),
                            t("Columns", "柱列"),
                            t("Edit", "编辑"),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.selectable_value(&mut state.page, index, label);
                        }
                    });
                    if state.page == 3 {
                        if local {
                            ui.weak(t("Select the whole object to edit building dimensions.",
                                "请选中整个对象再修改构件尺寸或添加标注。"));
                            return;
                        }
                        let [id] = self.selected.as_slice() else {
                            ui.label(t("Select one element to edit.", "请先选择一个构件。"));
                            return;
                        };
                        let Some(object) = self.objects.iter().find(|o| o.id == *id && o.editable)
                        else {
                            return;
                        };
                        ui.label(&object.name);
                        let component = self
                            .outliner_groups
                            .iter()
                            .any(|g| g.id == *id && g.component);
                        let Some(revision) = self.modeling.revision() else {
                            return;
                        };
                        if state
                            .edit
                            .as_ref()
                            .is_none_or(|e| e.id != *id || e.revision != revision)
                        {
                            state.edit = Some(EditInput {
                                id: id.clone(),
                                revision: revision.to_owned(),
                                height: object.local_height_mm.unwrap_or(3600.),
                                wall: object.wall.as_deref().copied(),
                            });
                        }
                        let edit = state.edit.as_mut().unwrap();
                        ui.push_id((id, revision), |ui| {
                            if let (Some(wall), Some(working)) =
                                (object.wall.as_deref(), edit.wall.as_mut())
                            {
                                numbers(ui, t("L T H", "长 厚 高"), &mut working.size);
                                if let Some(hole) = working.aperture.as_mut() {
                                    let door = wall.aperture.is_some_and(|a| a[1] == 0.);
                                    if door {
                                        numbers(ui, t("Door start", "门洞起距"), &mut hole[..1]);
                                    } else {
                                        numbers(ui, t("Start / sill", "起距 底高"), &mut hole[..2]);
                                    }
                                    numbers(ui, t("Clear W / H", "净宽 净高"), &mut hole[2..]);
                                }
                                if ui
                                    .add_enabled(
                                        !self.busy && working.changed_from(wall),
                                        egui::Button::new(t("Update wall", "修改墙体")),
                                    )
                                    .clicked()
                                {
                                    submit = Some(working.request(id, revision));
                                }
                                ui.weak(t(
                                    "Keep the original base and opening type.",
                                    "保留原基面和洞口类型。",
                                ));
                            } else if object.can_extrude() || object.local_height_mm.is_some() {
                                numbers(
                                    ui,
                                    t("Local Z", "局部 Z"),
                                    std::slice::from_mut(&mut edit.height),
                                );
                                let action = if object.can_extrude() {
                                    t("Extrude", "拉伸轮廓")
                                } else if component {
                                    t("Make unique and resize", "独立此实例并改高")
                                } else {
                                    t("Set local height", "修改局部高度")
                                };
                                let changed = object.local_height_mm.is_none_or(|old| {
                                    let scale = formo_api::Unit::Mm.metres();
                                    (old * scale) as f32 != (edit.height * scale) as f32
                                });
                                if ui
                                    .add_enabled(!self.busy && changed, egui::Button::new(action))
                                    .clicked()
                                {
                                    let mut request = crate::native::building::resize(
                                        object,
                                        component,
                                        edit.height,
                                    );
                                    request.base = Some(revision.to_owned());
                                    submit = Some(Ok(request));
                                }
                            } else {
                                ui.weak(t(
                                    "No editable extrusion on this object.",
                                    "此对象没有可修改的拉伸尺寸。",
                                ));
                            }
                        });
                        ui.separator();
                        numbers(
                            ui,
                            t("Dimension gap", "标注偏距"),
                            std::slice::from_mut(&mut state.dimension_gap),
                        );
                        ui.horizontal_wrapped(|ui| {
                            use formo_api::Axis;
                            for (axis, label) in [
                                (Axis::X, t("Dim X", "标注 X")),
                                (Axis::Y, t("Dim Y", "标注 Y")),
                                (Axis::Z, t("Dim Z", "标注 Z")),
                            ] {
                                if ui
                                    .add_enabled(!self.busy, egui::Button::new(label))
                                    .clicked()
                                {
                                    submit = Some(Ok(crate::native::building::dimension(
                                        id,
                                        axis,
                                        state.dimension_gap,
                                    )));
                                }
                            }
                        });
                        ui.weak(t(
                            "World axis · negative gap flips sides.",
                            "沿世界轴标注，负偏距可换边。",
                        ));
                        return;
                    }
                    let draft = &mut state.parts[state.page];
                    ui.push_id(state.page, |ui| {
                        if draft.part == Part::Wall
                            && let [id] = self.selected.as_slice()
                            && let Some(bounds) = self
                                .objects
                                .iter()
                                .find(|o| &o.id == id && o.editable)
                                .and_then(|o| o.bounds)
                        {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(t("Top bounds", "按选中件顶面"));
                                for (side, label) in [
                                    (Side::North, t("N", "北")),
                                    (Side::South, t("S", "南")),
                                    (Side::West, t("W", "西")),
                                    (Side::East, t("E", "东")),
                                ] {
                                    if ui.button(label).clicked()
                                        && let Err(error) = draft.along_top(bounds, side, cn)
                                    {
                                        self.error = Some(error);
                                    }
                                }
                            });
                            ui.weak(t(
                                "East and west inset by one wall thickness at each end.",
                                "东西墙两端各退一个墙厚。",
                            ));
                        }
                        field(ui, t("Name", "名称"), &mut draft.name);
                        numbers(ui, "X Y Z", &mut draft.origin);
                        let dimensions = match draft.part {
                            Part::Slab => t("L W T", "长 宽 厚"),
                            Part::Wall => t("L T H", "长 厚 高"),
                            Part::Columns => t("X Y H", "宽 深 高"),
                        };
                        numbers(ui, dimensions, &mut draft.size);
                        if draft.part != Part::Slab {
                            ui.horizontal(|ui| {
                                ui.label(t("Direction", "方向"));
                                ui.selectable_value(&mut draft.along_y, false, "+X");
                                ui.selectable_value(&mut draft.along_y, true, "+Y");
                            });
                        }
                        if draft.part == Part::Wall {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(&mut draft.opening, t("Opening", "洞口"));
                                if ui.button(t("Center door", "居中门洞")).clicked() {
                                    draft.centre_opening(true);
                                }
                                if ui.button(t("Center window", "居中窗洞")).clicked() {
                                    draft.centre_opening(false);
                                }
                            });
                            if draft.opening {
                                numbers(
                                    ui,
                                    t("Start / sill", "起距 底高"),
                                    &mut draft.aperture[..2],
                                );
                                numbers(
                                    ui,
                                    t("Clear W / H", "净宽 净高"),
                                    &mut draft.aperture[2..],
                                );
                            }
                        }
                        if draft.part == Part::Columns {
                            ui.horizontal(|ui| {
                                ui.label(t("Count", "数量"));
                                ui.add(egui::DragValue::new(&mut draft.count).range(1..=64));
                                ui.label(t("Pitch", "间距"));
                                ui.add(egui::DragValue::new(&mut draft.spacing).speed(1.));
                            });
                        }
                        field(ui, t("Layer", "图层"), &mut draft.layer);
                        field(ui, t("Paint", "材质"), &mut draft.material);
                        ui.horizontal(|ui| {
                            if let Some(material) = self
                                .materials
                                .iter()
                                .find(|m| m.name == draft.material.trim())
                            {
                                let [r, g, b, _] = material.color;
                                ui.colored_label(egui::Color32::from_rgb(r, g, b), "■");
                                ui.label(t("In model", "已有材质"));
                            } else if !draft.material.trim().is_empty() {
                                ui.color_edit_button_srgb(&mut draft.rgb);
                                ui.label(t("New paint", "新材质"));
                            }
                            if ui
                                .add_enabled(
                                    !self.busy && self.session.is_some(),
                                    egui::Button::new(t("Create", "创建")),
                                )
                                .clicked()
                            {
                                submit = Some(draft.request(&self.layers, &self.materials));
                            }
                        });
                        ui.weak(t(
                            "Uses the named layer as active.",
                            "创建时将指定图层设为活动层。",
                        ));
                    });
                });
            ui.add_space(6.);
        });
        if let Some(result) = submit {
            match result {
                Err(error) => self.error = Some(error),
                Ok(request) => {
                    self.set_tool(super::Tool::Select);
                    self.submit_native(
                        ui.ctx(),
                        request,
                        Update::Edited {
                            select_result: true,
                            line: false,
                        },
                    );
                }
            }
        }
    }
}
