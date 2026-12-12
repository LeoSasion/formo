use std::{
    collections::HashMap,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{self, Align, Context, FontId, Layout, RichText, Ui, Vec2};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

use super::{Gesture, Workbench};
use crate::{
    api,
    chrome::{self, INK, MUTED, PANEL},
};

#[derive(Clone, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Settings {
    length: String,
    precision: u8,
    area: String,
    area_precision: Option<u8>,
    volume: String,
    volume_precision: u8,
    angle: String,
    angle_precision: u8,
    decimal: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            length: "m".into(),
            precision: 2,
            area: "auto".into(),
            area_precision: None,
            volume: "auto".into(),
            volume_precision: 3,
            angle: "deg".into(),
            angle_precision: 1,
            decimal: ".".into(),
        }
    }
}

#[derive(Clone, Deserialize)]
pub(crate) struct LengthFormat {
    code: String,
    precision: u8,
    factor: f64,
    symbol: String,
    decimal: String,
    denominator: Option<u8>,
}

impl Default for LengthFormat {
    fn default() -> Self {
        Self {
            code: "m".into(),
            precision: 2,
            factor: 1.0,
            symbol: "m".into(),
            decimal: ".".into(),
            denominator: None,
        }
    }
}

impl LengthFormat {
    pub(crate) fn format(&self, metres: f64) -> String {
        let value = metres / self.factor;
        if !value.is_finite() {
            return "—".to_owned();
        }
        let precision = usize::from(self.precision.min(6));
        let mut result = match self.code.as_str() {
            "ft-in" | "ft-in-frac" => {
                let sign = if value < 0.0 { "-" } else { "" };
                let mut feet = (value.abs() / 12.0).floor();
                let inches = value.abs() - feet * 12.0;
                let mut shown = match self.denominator {
                    Some(denominator) => inches_fraction(inches, denominator),
                    None => format!("{inches:.precision$}"),
                };
                if shown.parse::<f64>() == Ok(12.0) {
                    feet += 1.0;
                    shown = match self.denominator {
                        Some(_) => "0".into(),
                        None => format!("{:.precision$}", 0.0),
                    };
                }
                let is_zero = feet == 0.0 && shown.parse::<f64>() == Ok(0.0);
                let sign = if is_zero { "" } else { sign };
                format!("{sign}{feet:.0}'{shown}\"")
            }
            "in-frac" => {
                let number = inches_fraction(value.abs(), self.denominator.unwrap_or(1));
                let sign = if value < 0.0 && number != "0" {
                    "-"
                } else {
                    ""
                };
                format!("{sign}{number}\"")
            }
            _ => {
                let number = decimal_length(value, precision);
                let space = if matches!(self.symbol.as_str(), "\"" | "'") {
                    ""
                } else {
                    " "
                };
                format!("{number}{space}{}", self.symbol)
            }
        };
        if self.decimal == "," {
            result = result.replace('.', ",");
        }
        result
    }
}

fn inches_fraction(inches: f64, denominator: u8) -> String {
    let denominator = u64::from(denominator.max(1));
    let scaled = (inches * denominator as f64).round_ties_even() as u64;
    let whole = scaled / denominator;
    let numerator = scaled % denominator;
    if numerator == 0 {
        return whole.to_string();
    }
    let divisor = 1u64 << numerator.trailing_zeros().min(denominator.trailing_zeros());
    let fraction = format!("{}/{}", numerator / divisor, denominator / divisor);
    if whole == 0 {
        fraction
    } else {
        format!("{whole} {fraction}")
    }
}

// Round the 12 significant decimal digits used by core.units, with a tie
// going away from zero. Keep the displayed precision and discard negative zero.
fn decimal_length(value: f64, precision: usize) -> String {
    let scientific = format!("{:.11e}", value.abs());
    let (digits, exponent) = scientific.split_once('e').unwrap();
    let digits = digits.replace('.', "");
    let exponent = exponent.parse::<i32>().unwrap() - 11 + precision as i32;
    let mut scaled = if exponent >= 0 {
        digits + &"0".repeat(exponent as usize)
    } else if exponent < -12 {
        "0".to_owned()
    } else {
        let digits = digits.parse::<u64>().unwrap();
        let divisor = 10_u64.pow((-exponent) as u32);
        ((digits + divisor / 2) / divisor).to_string()
    };
    let negative = value.is_sign_negative() && scaled.bytes().any(|digit| digit != b'0');
    if precision > 0 {
        if scaled.len() <= precision {
            scaled = "0".repeat(precision + 1 - scaled.len()) + &scaled;
        }
        scaled.insert(scaled.len() - precision, '.');
    }
    if negative {
        scaled.insert(0, '-');
    }
    scaled
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct UnitsSnapshot {
    settings: Settings,
    pub(crate) length: LengthFormat,
    angle_hint: String,
}

#[derive(Deserialize)]
struct Catalog {
    length: Vec<String>,
    area: Vec<String>,
    volume: Vec<String>,
    angle: Vec<String>,
    fractions: Vec<String>,
    symbols: HashMap<String, String>,
}

#[derive(Deserialize)]
struct Defaults {
    settings: Settings,
    catalog: Catalog,
}

#[derive(Deserialize)]
struct Preview {
    text: String,
}

#[derive(Deserialize)]
struct Values {
    values: Vec<Option<f32>>,
}

#[derive(Clone, Copy)]
pub(super) enum ValueTarget {
    Tool,
    MoveFields,
    Camera(super::camera_settings::CameraLength, usize, egui::Id),
    #[cfg(not(target_arch = "wasm32"))]
    WalkHeight(usize),
}

enum Reply {
    Defaults(u64, Result<Defaults, String>),
    Preview(u64, u64, Result<Preview, String>),
    Saved(Option<Settings>, Result<serde_json::Value, String>),
    Values(
        ValueTarget,
        String,
        Vec<String>,
        super::Tool,
        Result<Values, String>,
    ),
}

struct Dialog {
    number: u64,
    current: Settings,
    defaults: Settings,
    original_defaults: Settings,
    catalog: Option<Catalog>,
    new_documents: bool,
    preview_request: u64,
    preview: String,
    length: Option<f64>,
    area: Option<f64>,
    error: Option<String>,
}

pub(super) struct State {
    pub(super) document: UnitsSnapshot,
    pub(super) move_input: [String; 3],
    dialog: Option<Dialog>,
    serial: u64,
    replies: (Sender<Reply>, Receiver<Reply>),
}

impl Default for State {
    fn default() -> Self {
        Self {
            document: UnitsSnapshot::default(),
            move_input: Default::default(),
            dialog: None,
            serial: 0,
            replies: mpsc::channel(),
        }
    }
}

impl State {
    pub(super) fn length(&self, value: f32) -> String {
        self.document.length.format(f64::from(value))
    }

    pub(super) fn angle_hint(&self) -> &str {
        &self.document.angle_hint
    }

    fn request<T: DeserializeOwned>(
        &self,
        ctx: &Context,
        request: api::Request,
        event: impl FnOnce(Result<T, String>) -> Reply + Send + 'static,
    ) {
        let sender = self.replies.0.clone();
        let ctx = ctx.clone();
        api::fetch(request, move |result| {
            let value =
                result.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()));
            if sender.send(event(value)).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

impl Workbench {
    pub(super) fn load_units(&mut self, units: UnitsSnapshot) {
        if self.units.document.settings != units.settings {
            self.units.move_input = Default::default();
            self.value_text.clear();
        }
        self.viewport.set_length_format(units.length.clone());
        self.units.document = units;
    }

    pub(super) fn units_modal(&self) -> bool {
        self.units.dialog.is_some()
    }

    pub(super) fn open_units(&mut self, ctx: &Context) {
        if self.busy || self.units_modal() {
            return;
        }
        let Some(url) = self.session_url("unit-defaults") else {
            return;
        };
        let focus = self
            .selected
            .last()
            .or(self.focused_object.as_ref())
            .map(String::as_str);
        let (length, area) = self.viewport.unit_preview_measures(focus);
        self.units.serial += 1;
        let number = self.units.serial;
        let mut dialog = Dialog {
            number,
            current: self.units.document.settings.clone(),
            defaults: Settings::default(),
            original_defaults: Settings::default(),
            catalog: None,
            new_documents: false,
            preview_request: 0,
            preview: String::new(),
            length,
            area,
            error: None,
        };
        self.refresh_unit_preview(ctx, &mut dialog);
        self.units.dialog = Some(dialog);
        self.units
            .request(ctx, api::Request::get(url), move |result| {
                Reply::Defaults(number, result)
            });
    }

    fn refresh_unit_preview(&self, ctx: &Context, dialog: &mut Dialog) {
        let Some(url) = self.session_url("unit-preview") else {
            return;
        };
        let settings = if dialog.new_documents {
            &dialog.defaults
        } else {
            &dialog.current
        };
        let options = json!({"settings":settings, "length":dialog.length, "area":dialog.area});
        let number = dialog.number;
        dialog.preview_request += 1;
        let revision = dialog.preview_request;
        self.units
            .request(ctx, api::json_request(url, options), move |result| {
                Reply::Preview(number, revision, result)
            });
    }

    pub(super) fn parse_measurements(
        &mut self,
        ctx: &Context,
        target: ValueTarget,
        kind: &str,
        original: String,
        values: &[&str],
    ) {
        let Some(url) = self.session_url("unit-values").filter(|_| !self.busy) else {
            return;
        };
        let options = json!({"kind":kind, "values":values});
        let selected = self.selected.clone();
        let tool = self.tool;
        self.begin();
        self.units
            .request(ctx, api::json_request(url, options), move |result| {
                Reply::Values(target, original, selected, tool, result)
            });
    }

    pub(super) fn poll_units(&mut self, ctx: &Context) {
        while let Ok(reply) = self.units.replies.1.try_recv() {
            match reply {
                Reply::Defaults(number, result) => {
                    if let Some(dialog) = self.units.dialog.as_mut().filter(|d| d.number == number)
                    {
                        match result {
                            Ok(defaults) => {
                                dialog.original_defaults = defaults.settings.clone();
                                dialog.defaults = defaults.settings;
                                dialog.catalog = Some(defaults.catalog);
                            }
                            Err(error) => dialog.error = Some(error),
                        }
                    }
                }
                Reply::Preview(number, revision, result) => {
                    if let Some(dialog) = self.units.dialog.as_mut()
                        && dialog.number == number
                        && dialog.preview_request == revision
                        && let Ok(preview) = result
                    {
                        dialog.preview = preview.text;
                    }
                }
                Reply::Saved(document, result) => {
                    self.busy = false;
                    match result {
                        Ok(_) => {
                            self.units.dialog = None;
                            if let Some(settings) = document {
                                self.edit(ctx, json!({"op":"units_set", "settings":settings}));
                            }
                        }
                        Err(error) => {
                            if let Some(dialog) = &mut self.units.dialog {
                                dialog.error = Some(error);
                            }
                        }
                    }
                }
                Reply::Values(target, original, selected, tool, result) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    if let ValueTarget::WalkHeight(slot) = target {
                        let value = result.ok().and_then(|values| values.values.into_iter().next().flatten());
                        self.finish_walk_height(ctx, slot, original, value);
                        continue;
                    }
                    if let ValueTarget::Camera(field, slot, id) = target {
                        let value = result
                            .ok()
                            .and_then(|values| values.values.into_iter().next().flatten());
                        self.finish_camera_length(ctx, field, slot, id, original, value);
                        continue;
                    }
                    if self.selected != selected || self.tool != tool {
                        continue;
                    }
                    let result =
                        result.map(|values| values.values.into_iter().collect::<Option<Vec<_>>>());
                    let applied = match (&target, result.as_ref()) {
                        (ValueTarget::Tool, Ok(Some(values))) => {
                            self.finish_tool_value(ctx, &original, values)
                        }
                        (ValueTarget::MoveFields, Ok(Some(values))) => {
                            if let [x, y, z] = values.as_slice() {
                                self.edit_gesture(
                                    ctx,
                                    json!({"op":"move", "ids":self.selected,
                                           "delta":[x,y,z], "copy":self.alternate_mode}),
                                    Gesture::Idle,
                                );
                                true
                            } else {
                                false
                            }
                        }
                        _ => false,
                    };
                    if !applied {
                        if matches!(target, ValueTarget::Tool) {
                            self.value_text = original;
                            self.value_invalid = true;
                            self.value_focus = true;
                        }
                        self.error = result.err().or_else(|| {
                            Some(
                                self.t("Check the value and try again.", "请检查输入数值后重试。")
                                    .to_owned(),
                            )
                        });
                    }
                }
            }
        }
    }

    pub(super) fn units_dialog_ui(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.units.dialog.take() else {
            return;
        };
        let width = chrome::dialog_width(ctx, 752.0);
        let mut cancel = false;
        let mut apply = false;
        let before = (
            dialog.new_documents,
            dialog.current.clone(),
            dialog.defaults.clone(),
        );
        let shown = chrome::modal(ctx, "document-units", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.heading(self.t("Document Settings", "文档设置"));
                if width >= 540.0 {
                    ui.separator();
                    ui.add(egui::Label::new(&self.document_name).truncate());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), !self.busy)
                        .clicked();
                });
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(12.0);
            let tab_labels = [
                self.t("Units", "单位"),
                self.t("New Document Defaults", "新文档默认值"),
            ];
            if width >= 580.0 {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 20.0;
                    egui::Frame::new().fill(PANEL).show(ui, |ui| {
                        ui.vertical(|ui| {
                            unit_tabs(ui, tab_labels, &mut dialog.new_documents, 167.0)
                        });
                    });
                    ui.vertical(|ui| self.units_form(ui, &mut dialog));
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    unit_tabs(ui, tab_labels, &mut dialog.new_documents, 0.0);
                });
                ui.add_space(7.0);
                self.units_form(ui, &mut dialog);
            }
            chrome::dialog_footer(ui, |ui| {
                let changed = dialog.current != self.units.document.settings
                    || dialog.defaults != dialog.original_defaults;
                apply |= ui
                    .add_enabled(
                        !self.busy && changed && dialog.catalog.is_some(),
                        chrome::dialog_primary(self.t("Apply", "应用")),
                    )
                    .clicked();
                cancel |= ui
                    .add_enabled(
                        !self.busy,
                        chrome::dialog_secondary(self.t("Cancel", "取消")),
                    )
                    .clicked();
            });
        });
        if !self.busy && (cancel || shown.should_close()) {
            return;
        }
        if apply {
            let document =
                (dialog.current != self.units.document.settings).then(|| dialog.current.clone());
            if dialog.defaults != dialog.original_defaults {
                if let Some(url) = self.session_url("unit-defaults") {
                    self.begin();
                    dialog.error = None;
                    self.units.request(
                        ctx,
                        api::json_request(url, json!(dialog.defaults)),
                        move |result| Reply::Saved(document, result),
                    );
                }
            } else if let Some(settings) = document {
                self.edit(ctx, json!({"op":"units_set", "settings":settings}));
                return;
            }
        }
        if before
            != (
                dialog.new_documents,
                dialog.current.clone(),
                dialog.defaults.clone(),
            )
        {
            self.refresh_unit_preview(ctx, &mut dialog);
        }
        self.units.dialog = Some(dialog);
    }

    fn units_form(&self, ui: &mut Ui, dialog: &mut Dialog) {
        if let Some(error) = &dialog.error {
            ui.colored_label(egui::Color32::DARK_RED, error);
        }
        let Some(catalog) = &dialog.catalog else {
            if dialog.error.is_none() {
                ui.spinner();
            }
            return;
        };
        let settings = if dialog.new_documents {
            &mut dialog.defaults
        } else {
            &mut dialog.current
        };
        ui.add_enabled_ui(!self.busy, |ui| {
            let column = (ui.available_width() - 162.0).clamp(86.0, 282.0);
            egui::Grid::new("document unit fields")
                .num_columns(3)
                .spacing(Vec2::new(10.0, 11.0))
                .show(ui, |ui| {
                    ui.label(self.t("Length", "长度"));
                    self.unit_choice(
                        ui,
                        "length",
                        &mut settings.length,
                        &catalog.length,
                        catalog,
                        column,
                        false,
                    );
                    let fractional = settings.length.ends_with("-frac");
                    precision_choice(
                        ui,
                        "length",
                        &mut settings.precision,
                        if fractional {
                            Some(&catalog.fractions)
                        } else {
                            None
                        },
                        self.chinese,
                    );
                    ui.end_row();
                    ui.label(self.t("Area", "面积"));
                    self.unit_choice(
                        ui,
                        "area",
                        &mut settings.area,
                        &catalog.area,
                        catalog,
                        column,
                        true,
                    );
                    let fallback = settings.precision;
                    chrome::combo_box("area precision")
                        .width(74.0)
                        .selected_text(precision_text(
                            settings.area_precision.unwrap_or(fallback),
                            self.chinese,
                        ))
                        .show_ui(ui, |ui| {
                            chrome::combo_option(
                                ui,
                                &mut settings.area_precision,
                                None,
                                self.t("Follow Length", "跟随长度"),
                            );
                            for places in 0..=6 {
                                chrome::combo_option(
                                    ui,
                                    &mut settings.area_precision,
                                    Some(places),
                                    precision_text(places, self.chinese),
                                );
                            }
                        });
                    ui.end_row();
                    ui.label(self.t("Volume", "体积"));
                    self.unit_choice(
                        ui,
                        "volume",
                        &mut settings.volume,
                        &catalog.volume,
                        catalog,
                        column,
                        true,
                    );
                    precision_choice(
                        ui,
                        "volume",
                        &mut settings.volume_precision,
                        None,
                        self.chinese,
                    );
                    ui.end_row();
                    ui.label(self.t("Angle", "角度"));
                    self.unit_choice(
                        ui,
                        "angle",
                        &mut settings.angle,
                        &catalog.angle,
                        catalog,
                        column,
                        false,
                    );
                    precision_choice(
                        ui,
                        "angle",
                        &mut settings.angle_precision,
                        None,
                        self.chinese,
                    );
                    ui.end_row();
                    ui.label(self.t("Decimal", "小数点"));
                    chrome::combo_box("decimal separator")
                        .width(column)
                        .selected_text(&settings.decimal)
                        .show_ui(ui, |ui| {
                            for symbol in [".", ","] {
                                chrome::combo_option(
                                    ui,
                                    &mut settings.decimal,
                                    symbol.into(),
                                    symbol,
                                );
                            }
                        });
                    ui.end_row();
                });
            if dialog.length.is_some() || dialog.area.is_some() {
                ui.add_space(9.0);
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(self.t("Preview", "预览")).color(MUTED));
                    ui.label(&dialog.preview);
                });
            }
        });
    }

    fn unit_choice(
        &self,
        ui: &mut Ui,
        id: &str,
        value: &mut String,
        choices: &[String],
        catalog: &Catalog,
        width: f32,
        auto: bool,
    ) {
        let name = |code: &str| {
            let title = match code {
                "auto" => self.t("Follow Length", "跟随长度"),
                "m" => self.t("Metres", "米"),
                "cm" => self.t("Centimetres", "厘米"),
                "mm" => self.t("Millimetres", "毫米"),
                "in" => self.t("Decimal Inches", "十进制英寸"),
                "ft" => self.t("Decimal Feet", "十进制英尺"),
                "ft-in" => self.t("Feet and Inches", "英尺和英寸"),
                "in-frac" => self.t("Fractional Inches", "分数英寸"),
                "ft-in-frac" => self.t("Fractional Feet and Inches", "分数英尺和英寸"),
                "mm2" => self.t("Square Millimetres", "平方毫米"),
                "cm2" => self.t("Square Centimetres", "平方厘米"),
                "m2" => self.t("Square Metres", "平方米"),
                "ha" => self.t("Hectares", "公顷"),
                "in2" => self.t("Square Inches", "平方英寸"),
                "ft2" => self.t("Square Feet", "平方英尺"),
                "yd2" => self.t("Square Yards", "平方码"),
                "acre" => self.t("Acres", "英亩"),
                "cm3" => self.t("Cubic Centimetres", "立方厘米"),
                "m3" => self.t("Cubic Metres", "立方米"),
                "l" => self.t("Litres", "升"),
                "in3" => self.t("Cubic Inches", "立方英寸"),
                "ft3" => self.t("Cubic Feet", "立方英尺"),
                "yd3" => self.t("Cubic Yards", "立方码"),
                "gal" => self.t("US Gallons", "美制加仑"),
                "deg" => self.t("Degrees", "度"),
                "rad" => self.t("Radians", "弧度"),
                "grad" => self.t("Gradians", "百分度"),
                _ => return code.to_owned(),
            };
            catalog
                .symbols
                .get(code)
                .map_or_else(|| title.to_owned(), |symbol| format!("{title} ({symbol})"))
        };
        chrome::combo_box(("unit", id))
            .width(width)
            .truncate()
            .selected_text(name(value))
            .show_ui(ui, |ui| {
                if auto {
                    chrome::combo_option(ui, value, "auto".into(), name("auto"));
                }
                for code in choices {
                    chrome::combo_option(ui, value, code.clone(), name(code));
                }
            });
    }
}

fn unit_tabs(ui: &mut Ui, labels: [&str; 2], defaults: &mut bool, width: f32) {
    let captions = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(14.0), INK)
    });
    let widest = captions
        .iter()
        .map(|text| text.size().x + 22.0)
        .fold(width, f32::max);
    for ((is_default, name), text) in [false, true].into_iter().zip(labels).zip(captions) {
        let selected = *defaults == is_default;
        let width = if width > 0.0 {
            widest
        } else {
            text.size().x + 22.0
        };
        let response = ui.add(
            egui::Button::new("")
                .frame(false)
                .min_size(Vec2::new(width, 43.0)),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
        });
        if ui.layout().main_dir.is_horizontal() {
            ui.painter().add(chrome::horizontal_control_background(&response, response.rect, selected));
        } else {
            chrome::paint_control(ui, &response, response.rect, selected);
        }
        ui.painter().galley(
            response.rect.left_center() + Vec2::new(11.0, -text.size().y / 2.0),
            text,
            INK,
        );
        if response.clicked() {
            *defaults = is_default;
        }
    }
}

fn precision_text(places: u8, chinese: bool) -> String {
    if chinese {
        format!("{places} 位")
    } else {
        format!("{places} places")
    }
}

fn precision_choice(
    ui: &mut Ui,
    id: &str,
    precision: &mut u8,
    fractions: Option<&[String]>,
    chinese: bool,
) {
    let label = |places| match fractions {
        Some(items) => items[usize::from(places)].clone(),
        None => precision_text(places, chinese),
    };
    let max = fractions.map_or(6, |items| items.len().saturating_sub(1) as u8);
    chrome::combo_box(("precision", id))
        .width(74.0)
        .selected_text(label((*precision).min(max)))
        .show_ui(ui, |ui| {
            for places in 0..=max {
                chrome::combo_option(ui, precision, places, label(places));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_labels_follow_wire_units_rounding_and_decimal_separator() {
        let format = LengthFormat {
            code: "cm".into(),
            factor: 0.01,
            symbol: "cm".into(),
            precision: 1,
            decimal: ",".into(),
            denominator: None,
        };
        assert_eq!(format.format(1.2345), "123,5 cm");
        assert_eq!(format.format(-0.00001), "0,0 cm");

        let fraction = LengthFormat {
            code: "ft-in-frac".into(),
            factor: 0.0254,
            symbol: "\"".into(),
            precision: 2,
            decimal: ".".into(),
            denominator: Some(16),
        };
        assert_eq!(fraction.format(1.5 * 0.0254), "0'1 1/2\"");
        assert_eq!(fraction.format(11.99 * 0.0254), "1'0\"");
        assert_eq!(fraction.format(-25.5 * 0.0254), "-2'1 1/2\"");
    }
}
