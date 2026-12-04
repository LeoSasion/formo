use eframe::egui::{self, RichText, Ui, Vec2};

use super::{
    Tool, Workbench,
    inspector::{field_row, settings_section},
};
use crate::{
    chrome,
    viewport::{CameraLens, HomeCamera},
};

const LENSES: [f32; 9] = [14.0, 18.0, 24.0, 28.0, 35.0, 50.0, 85.0, 105.0, 135.0];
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
        super::inspector::settings_header(
            ui,
            t("Camera Settings", "相机设置"),
            t("Close", "关闭"),
            self.icons.image("window_close", 16.0),
            &mut close,
        );
        egui::TopBottomPanel::bottom("camera_actions")
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(20, 16)))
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
        let aspect = pose.frame_aspect.unwrap_or(self.viewport.camera_aspect());
        egui::ScrollArea::vertical()
            .id_salt("camera_settings")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(20, 14))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        ui.label(
                            RichText::new(t("Lens and frame", "镜头与画幅"))
                                .size(22.0)
                                .strong(),
                        );
                        ui.add_space(3.0);
                        projection(ui, &mut pose, chinese);
                        let sensor = pose.lens.sensor.unwrap_or(SENSORS[0].0);
                        let picture_height = sensor_picture_height(sensor, aspect);
                        ui.add_enabled_ui(pose.perspective, |ui| {
                            lens(ui, &mut pose, picture_height, chinese);
                        });
                        sensor_field(ui, &mut pose, chinese);
                        shift(ui, t("Vertical shift", "垂直偏移"), &mut pose.lens.shift_y);
                        frame_field(ui, &mut pose, chinese);
                        ui.add_space(5.0);
                        settings_section(ui, t("Position", "位置"), |ui| {
                            let mut eye = pose.eye();
                            let mut target = pose.target;
                            let changed = coordinates(
                                ui,
                                t("Eye (X, Y, Z)", "相机坐标（X、Y、Z）"),
                                &mut eye,
                            ) | coordinates(
                                ui,
                                t("Looks at (X, Y, Z)", "目标坐标（X、Y、Z）"),
                                &mut target,
                            );
                            if changed {
                                pose.place(eye, target);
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
                            clip(
                                ui,
                                t("Near clipping", "近端裁剪"),
                                &mut pose.lens.clip_near,
                                near,
                                0.001,
                                pose.lens
                                    .clip_far
                                    .map_or(1000000.0, |far| (far - 0.001).max(0.001)),
                                chinese,
                            );
                            clip(
                                ui,
                                t("Far clipping", "远端裁剪"),
                                &mut pose.lens.clip_far,
                                far,
                                pose.lens
                                    .clip_near
                                    .map_or(0.01, |near| (near + 0.001).max(0.01)),
                                1000000.0,
                                chinese,
                            );
                        });
                    });
            });
        if reset {
            pose.lens = CameraLens {
                two_point: pose.lens.two_point,
                sensor: pose.lens.sensor,
                ..CameraLens::default()
            };
            pose.roll_deg = 0.0;
            pose.frame_aspect = None;
        }
        if pose != original && !self.viewport.locked {
            self.viewport.apply_pose(&pose);
            self.set_dirty(true);
        }
        self.camera_open = !close;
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

fn coordinates(ui: &mut Ui, label: &str, values: &mut [f32; 3]) -> bool {
    ui.label(label);
    ui.horizontal(|ui| {
        let mut changed = false;
        for (axis, value) in ["X", "Y", "Z"].into_iter().zip(values) {
            changed |= ui
                .add(
                    egui::DragValue::new(value)
                        .range(-1000000.0..=1000000.0)
                        .speed(0.01)
                        .fixed_decimals(3)
                        .suffix(" m"),
                )
                .on_hover_text(axis)
                .changed();
        }
        changed
    })
    .inner
}

fn clip(
    ui: &mut Ui,
    label: &str,
    value: &mut Option<f32>,
    automatic: f32,
    min: f32,
    max: f32,
    chinese: bool,
) {
    let mut manual = value.is_some();
    let mut metres = value.unwrap_or(automatic).clamp(min, max);
    field_row(ui, label, |ui| {
        ui.checkbox(&mut manual, if chinese { "手动" } else { "Manual" });
        ui.add_enabled(
            manual,
            egui::DragValue::new(&mut metres)
                .range(min..=max)
                .speed(0.01)
                .fixed_decimals(3)
                .suffix(" m"),
        );
    });
    *value = manual.then_some(metres);
}
