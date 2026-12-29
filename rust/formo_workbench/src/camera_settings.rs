use eframe::egui::{self, RichText, Ui, Vec2};

use super::{
    Tool, Workbench,
    inspector::{field_row, settings_section},
    units::{LengthFormat, ValueTarget},
};
use crate::{
    chrome,
    viewport::{CameraLens, HomeCamera},
};

const LENSES: [f32; 9] = [14.0, 18.0, 24.0, 28.0, 35.0, 50.0, 85.0, 105.0, 135.0];

#[derive(Clone, Copy, Hash)]
pub(super) enum CameraLength {
    Eye(usize),
    Target(usize),
    Near,
    Far,
}

#[derive(Clone)]
struct LengthDraft {
    text: String,
    invalid: bool,
}

type LengthRequest = Option<(CameraLength, egui::Id, String)>;
const SENSORS: [([f32; 2], &str, &str); 4] = [
    ([36.0, 24.0], "Full Frame", "全画幅"),
    ([23.6, 15.6], "APS-C", "APS-C"),
    ([17.3, 13.0], "Micro 4/3", "微型 4/3"),
    ([24.9, 18.7], "Super 35", "Super 35"),
];
pub(crate) const FRAMES: [(f32, &str); 7] = [
    (16.0 / 9.0, "16:9"),
    (4.0 / 3.0, "4:3"),
    (1.5, "3:2"),
    (1.0, "1:1"),
    (std::f32::consts::SQRT_2, "A (√2:1)"),
    (2.39, "2.39:1"),
    (9.0 / 16.0, "9:16"),
];

pub(crate) fn frame_label(aspect: f32) -> Option<&'static str> {
    FRAMES
        .iter()
        .find(|(ratio, _)| (aspect - ratio).abs() < 0.001)
        .map(|(_, label)| *label)
}

fn sensor_picture_height(sensor: [f32; 2], aspect: f32) -> f32 {
    sensor[1].min(sensor[0] / aspect)
}

fn focal_for_fov(height: f32, fov: f32) -> f32 {
    height / (2.0 * (0.5 * fov.to_radians()).tan())
}

fn fov_for_focal(height: f32, focal: f32) -> f32 {
    (2.0 * (height / (2.0 * focal)).atan())
        .to_degrees()
        .clamp(1.0, 120.0)
}

impl Workbench {
    pub(super) fn cancel_lens_input(&mut self) {
        if self.tool == Tool::Zoom && !self.value_text.is_empty() {
            self.value_text.clear();
            self.value_focus = false;
            if self.value_invalid {
                self.error = None;
                self.value_invalid = false;
            }
        }
    }

    fn zoom_picture_height(&self, pose: &HomeCamera) -> f32 {
        sensor_picture_height(
            pose.lens.sensor.unwrap_or(SENSORS[0].0),
            pose.frame_aspect.unwrap_or(self.viewport.camera_aspect()),
        )
    }

    pub(super) fn zoom_lens_readout(&self) -> String {
        if self.viewport.locked {
            return self.t("Locked", "视口已锁定").into();
        }
        let pose = self.viewport.camera_pose();
        if !pose.perspective {
            return self.t("Parallel", "平行投影").into();
        }
        let focal = focal_for_fov(self.zoom_picture_height(&pose), pose.fov_deg);
        format!("{focal:.1} mm  {:.1}°", pose.fov_deg)
    }

    pub(super) fn apply_zoom_lens(&mut self, text: &str) -> Result<(), &'static str> {
        if self.viewport.locked {
            return Err(self.t(
                "Unlock the view to change the lens.",
                "请先解锁视口再调整镜头。",
            ));
        }
        let pose = self.viewport.camera_pose();
        if !pose.perspective {
            return Err(self.t(
                "Switch to perspective to change the lens.",
                "请先切换到透视视图再调整镜头。",
            ));
        }
        // Camera units are independent of the document's length and angle units.
        let input = text.trim().to_ascii_lowercase();
        let mm = input.strip_suffix("mm");
        let number = mm
            .or_else(|| input.strip_suffix("deg"))
            .or_else(|| input.strip_suffix('°'))
            .unwrap_or(&input)
            .trim_end()
            .replace(',', ".");
        let Some(value) = number.parse::<f32>().ok().filter(|n| {
            n.is_finite() && *n > 0. && number.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        }) else {
            return Err(self.t(
                "Enter a lens such as 35mm or 60deg.",
                "请输入焦距或视场角，例如 35mm 或 60deg。",
            ));
        };
        let degrees = if mm.is_some() {
            fov_for_focal(self.zoom_picture_height(&pose), value)
        } else {
            value.clamp(1., 120.)
        };
        if self.viewport.set_lens_degrees(degrees) {
            self.mark_document_changed();
        }
        Ok(())
    }

    pub(super) fn open_camera_settings(&mut self) {
        self.set_tool(Tool::Select);
        self.camera_open = true;
    }

    pub(super) fn camera_settings_panel(&mut self, ui: &mut Ui) {
        let chinese = self.chinese;
        let t = |en, zh| if chinese { zh } else { en };
        let original = self.viewport.camera_pose();
        let mut pose = original;
        let mut close = false;
        let mut reset = false;
        let mut request = None;
        let slot = self.viewport.slot();
        let format = &self.units.document.length;
        super::inspector::settings_header(
            ui,
            t("Camera Settings", "相机设置"),
            t("Close", "关闭"),
            self.icons.image("window_close", 16.0),
            &mut close,
        );
        egui::TopBottomPanel::bottom("camera_actions")
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(super::inspector::panel_margin(ui, 16)))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    reset = ui
                        .add(chrome::dialog_secondary(t("Reset lens", "重置镜头")))
                        .clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close |= ui
                            .add(
                                egui::Button::new(t("Close", "关闭"))
                                    .min_size(Vec2::new(82.0, 36.0)),
                            )
                            .clicked();
                    });
                });
            });
        egui::ScrollArea::vertical()
            .id_salt("camera_settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(super::inspector::panel_margin(ui, 20))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        ui.label(
                            RichText::new(t("Lens and frame", "镜头与画幅"))
                                .size(22.0)
                                .strong(),
                        );
                        ui.add_space(3.0);
                        projection(ui, &mut pose, chinese);
                        let picture_height = self.zoom_picture_height(&pose);
                        ui.add_enabled_ui(pose.perspective, |ui| {
                            lens(ui, &mut pose, picture_height, chinese);
                        });
                        sensor_field(ui, &mut pose, chinese);
                        shift(ui, t("Vertical shift", "垂直偏移"), &mut pose.lens.shift_y);
                        frame_field(ui, &mut pose, chinese);
                        ui.add_space(5.0);
                        settings_section(ui, t("Position", "位置"), |ui| {
                            for (target, label, values) in [
                                (false, t("Eye", "视点"), pose.eye()),
                                (true, t("Target", "目标"), pose.target),
                            ] {
                                ui.label(RichText::new(label).color(chrome::colors(ui).muted));
                                for (axis, value) in values.into_iter().enumerate() {
                                    let field = if target {
                                        CameraLength::Target(axis)
                                    } else {
                                        CameraLength::Eye(axis)
                                    };
                                    length_field(
                                        ui,
                                        ["X", "Y", "Z"][axis],
                                        field,
                                        slot,
                                        value,
                                        format,
                                        chinese,
                                        &mut request,
                                    );
                                }
                            }
                        });
                        settings_section(
                            ui,
                            t("Angle, roll and shift", "角度、滚转与偏移"),
                            |ui| {
                                ui.add_enabled_ui(pose.perspective, |ui| {
                                    number(
                                        ui,
                                        t("Field of view", "垂直视场角"),
                                        &mut pose.fov_deg,
                                        1.0..=120.0,
                                        "°",
                                    );
                                });
                                ui.add_enabled_ui(!pose.lens.two_point, |ui| {
                                    number(
                                        ui,
                                        t("Roll", "滚转"),
                                        &mut pose.roll_deg,
                                        -180.0..=180.0,
                                        "°",
                                    );
                                });
                                shift(
                                    ui,
                                    t("Horizontal shift", "水平偏移"),
                                    &mut pose.lens.shift_x,
                                );
                            },
                        );
                        settings_section(ui, t("Clipping", "裁剪"), |ui| {
                            let (near, far) = self.viewport.clipping_distances();
                            for (label, field, value, automatic) in [
                                (
                                    t("Manual near clipping", "手动近端裁剪"),
                                    CameraLength::Near,
                                    &mut pose.lens.clip_near,
                                    near,
                                ),
                                (
                                    t("Manual far clipping", "手动远端裁剪"),
                                    CameraLength::Far,
                                    &mut pose.lens.clip_far,
                                    far,
                                ),
                            ] {
                                let mut manual = value.is_some();
                                if ui.checkbox(&mut manual, label).changed() {
                                    *value = manual.then_some(automatic);
                                }
                                ui.add_enabled_ui(manual, |ui| {
                                    length_field(
                                        ui,
                                        t("Distance", "距离"),
                                        field,
                                        slot,
                                        value.unwrap_or(automatic),
                                        format,
                                        chinese,
                                        &mut request,
                                    );
                                });
                            }
                        });
                    });
            });
        if reset {
            pose.lens = CameraLens {
                two_point: pose.lens.two_point,
                sensor: pose.lens.sensor,
                composition_guide: pose.lens.composition_guide,
                composition_turn: pose.lens.composition_turn,
                ..CameraLens::default()
            };
            pose.roll_deg = 0.0;
            pose.frame_aspect = None;
        }
        if pose != original && !self.viewport.locked {
            self.viewport.apply_pose(&pose);
            self.mark_document_changed();
        }
        self.camera_open = !close;
        if !close
            && !self.viewport.locked
            && let Some((field, id, text)) = request
        {
            let value = text.clone();
            self.parse_measurements(
                ui.ctx(),
                ValueTarget::Camera(field, slot, id),
                "length",
                text,
                &[&value],
            );
        }
    }

    pub(super) fn finish_camera_length(
        &mut self,
        ctx: &egui::Context,
        field: CameraLength,
        slot: usize,
        id: egui::Id,
        text: String,
        value: Option<f32>,
    ) {
        if !self.camera_open || self.viewport.slot() != slot || self.viewport.locked {
            return;
        }
        let mut pose = self.viewport.camera_pose();
        let applied = value
            .filter(|value| value.is_finite() && value.abs() <= 1_000_000.0)
            .is_some_and(|value| {
                match field {
                    CameraLength::Eye(axis) | CameraLength::Target(axis) => {
                        let mut eye = pose.eye();
                        let mut target = pose.target;
                        if matches!(field, CameraLength::Eye(_)) {
                            eye[axis] = value
                        } else {
                            target[axis] = value
                        }
                        if glam::Vec3::from_array(eye)
                            .distance_squared(glam::Vec3::from_array(target))
                            < 1.0e-8
                        {
                            return false;
                        }
                        pose.place(eye, target);
                    }
                    CameraLength::Near
                        if value >= 0.001 && pose.lens.clip_far.is_none_or(|far| value < far) =>
                    {
                        pose.lens.clip_near = Some(value)
                    }
                    CameraLength::Far
                        if value >= 0.01 && pose.lens.clip_near.is_none_or(|near| value > near) =>
                    {
                        pose.lens.clip_far = Some(value)
                    }
                    _ => return false,
                }
                true
            });
        if applied {
            ctx.data_mut(|data| data.remove::<LengthDraft>(id));
            self.viewport.apply_pose(&pose);
            self.mark_document_changed();
        } else {
            ctx.data_mut(|data| {
                data.insert_temp(
                    id,
                    LengthDraft {
                        text,
                        invalid: true,
                    },
                )
            });
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
    }
}

fn projection(ui: &mut Ui, pose: &mut HomeCamera, chinese: bool) {
    let t = |en, zh| if chinese { zh } else { en };
    let mut selected = if !pose.perspective {
        2
    } else {
        usize::from(pose.lens.two_point)
    };
    let labels = [
        t("Perspective", "透视"),
        t("Two-point perspective", "两点透视"),
        t("Parallel", "平行投影"),
    ];
    field_row(ui, t("Projection", "投影"), |ui| {
        chrome::combo_box("camera_projection")
            .width(ui.available_width())
            .selected_text(labels[selected])
            .show_ui(ui, |ui| {
                for (i, label) in labels.into_iter().enumerate() {
                    chrome::combo_option(ui, &mut selected, i, label);
                }
            });
        pose.perspective = selected != 2;
        pose.lens.two_point = selected == 1;
    });
}

fn lens(ui: &mut Ui, pose: &mut HomeCamera, picture_height: f32, chinese: bool) {
    let mut focal = focal_for_fov(picture_height, pose.fov_deg);
    field_row(ui, if chinese { "镜头" } else { "Lens" }, |ui| {
        let preset = LENSES
            .iter()
            .find(|mm| (focal - *mm).abs() < 0.05)
            .map_or_else(
                || if chinese { "自定义" } else { "Custom" }.into(),
                |mm| format!("{mm} mm"),
            );
        chrome::combo_box("camera_lens")
            .width(ui.available_width())
            .selected_text(preset)
            .show_ui(ui, |ui| {
                for mm in LENSES {
                    if chrome::combo_option(ui, &mut focal, mm, &format!("{mm} mm")).clicked() {
                        pose.fov_deg = fov_for_focal(picture_height, focal);
                    }
                }
            });
    });
    field_row(ui, if chinese { "焦距" } else { "Focal length" }, |ui| {
        if ui
            .add(
                egui::DragValue::new(&mut focal)
                    .range(0.1..=5000.0)
                    .suffix(" mm")
                    .fixed_decimals(1)
                    .speed(0.1),
            )
            .changed()
        {
            pose.fov_deg = fov_for_focal(picture_height, focal);
        }
    });
}

fn sensor_field(ui: &mut Ui, pose: &mut HomeCamera, chinese: bool) {
    let custom = if chinese { "自定义" } else { "Custom" };
    let mut size = pose.lens.sensor.unwrap_or(SENSORS[0].0);
    let choice = SENSORS
        .iter()
        .find(|(dimensions, _, _)| *dimensions == size);
    let label = choice.map_or(custom, |(_, en, zh)| if chinese { *zh } else { *en });
    field_row(ui, if chinese { "传感器" } else { "Sensor" }, |ui| {
        chrome::combo_box("camera_sensor")
            .width(ui.available_width())
            .selected_text(label)
            .show_ui(ui, |ui| {
                for (dimensions, en, zh) in SENSORS {
                    if chrome::combo_option(
                        ui,
                        &mut size,
                        dimensions,
                        if chinese { zh } else { en },
                    )
                    .on_hover_text(format!("{} × {} mm", dimensions[0], dimensions[1]))
                    .clicked()
                    {
                        pose.lens.sensor = (dimensions != SENSORS[0].0).then_some(dimensions);
                    }
                }
                if ui.selectable_label(choice.is_none(), custom).clicked() && choice.is_some() {
                    pose.lens.sensor = Some([30.0, 20.0]);
                    ui.close();
                }
            });
    });
    if choice.is_none() {
        field_row(
            ui,
            if chinese {
                "传感器尺寸"
            } else {
                "Sensor size"
            },
            |ui| {
                let mut changed = false;
                for (axis, value) in size.iter_mut().enumerate() {
                    let response = ui.add(
                        egui::DragValue::new(value)
                            .range(1.0..=100.0)
                            .speed(0.1)
                            .fixed_decimals(1)
                            .suffix(" mm"),
                    );
                    response.clone().on_hover_text(match (chinese, axis) {
                        (false, 0) => "Sensor width",
                        (false, _) => "Sensor height",
                        (true, 0) => "传感器宽度",
                        (true, _) => "传感器高度",
                    });
                    changed |= response.changed();
                }
                if changed {
                    pose.lens.sensor = Some(size);
                }
            },
        );
    }
}

fn frame_field(ui: &mut Ui, pose: &mut HomeCamera, chinese: bool) {
    let none = if chinese { "无画幅" } else { "No frame" };
    field_row(ui, if chinese { "画幅" } else { "Frame" }, |ui| {
        let label = pose.frame_aspect.map_or_else(
            || none.into(),
            |aspect| frame_label(aspect).map_or_else(|| format!("{aspect:.2}:1"), str::to_owned),
        );
        chrome::combo_box("camera_frame")
            .width(ui.available_width())
            .selected_text(label)
            .show_ui(ui, |ui| {
                chrome::combo_option(ui, &mut pose.frame_aspect, None, none);
                for (ratio, label) in FRAMES {
                    chrome::combo_option(ui, &mut pose.frame_aspect, Some(ratio), label);
                }
            });
    });
}

fn shift(ui: &mut Ui, label: &str, value: &mut f32) {
    let mut percent = *value * 100.0;
    if number(ui, label, &mut percent, -100.0..=100.0, "%") {
        *value = percent / 100.0;
    }
}

fn number(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut changed = false;
    field_row(ui, label, |ui| {
        changed = ui
            .add(
                egui::DragValue::new(value)
                    .range(range)
                    .suffix(suffix)
                    .speed(0.1)
                    .fixed_decimals(1),
            )
            .changed();
    });
    changed
}

fn length_field(
    ui: &mut Ui,
    label: &str,
    field: CameraLength,
    slot: usize,
    metres: f32,
    format: &LengthFormat,
    chinese: bool,
    request: &mut LengthRequest,
) {
    let id = ui.id().with(("camera-length", slot, field));
    let committed = format.format(f64::from(metres));
    let mut draft = ui
        .data(|data| data.get_temp::<LengthDraft>(id))
        .unwrap_or_else(|| LengthDraft {
            text: committed.clone(),
            invalid: false,
        });
    field_row(ui, label, |ui| {
        let input = egui::TextEdit::singleline(&mut draft.text)
            .id(id)
            .return_key(None)
            .horizontal_align(egui::Align::Max)
            .desired_width(ui.available_width());
        let response = ui.add(chrome::dialog_input(input));
        if response.changed() {
            draft.invalid = false;
        }
        if response.has_focus() {
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                draft.text = committed.clone();
                draft.invalid = false;
                response.surrender_focus();
                egui::TextEdit::store_state(ui.ctx(), id, Default::default());
            } else if ui
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                *request = Some((field, id, draft.text.clone()));
            }
        }
        if draft.invalid {
            ui.painter().hline(
                response.rect.x_range(),
                response.rect.bottom(),
                egui::Stroke::new(1.5_f32, chrome::colors(ui).marker),
            );
        }
    });
    if draft.invalid {
        let example = format.format(2.4);
        ui.colored_label(
            chrome::colors(ui).marker,
            if chinese {
                format!("请输入有效长度，例如 {example}。")
            } else {
                format!("Enter a valid length, for example {example}.")
            },
        );
    }
    if draft.invalid || ui.memory(|memory| memory.has_focus(id)) {
        ui.data_mut(|data| data.insert_temp(id, draft));
    } else {
        ui.data_mut(|data| data.remove::<LengthDraft>(id));
    }
}
