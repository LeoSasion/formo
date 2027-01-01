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
    chrome,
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
    #[serde(skip)]
    angle: Option<AngleFormat>,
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
            angle: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct AngleFormat {
    per_degree: f64,
    suffix: &'static str,
    digits: u8,
}

impl LengthFormat {
    pub(crate) fn angle(&self, degrees: f64) -> String {
        if !degrees.is_finite() {
            return "—".into();
        }
        let fmt = self.angle.unwrap_or(AngleFormat {
            per_degree: 1.,
            suffix: "°",
            digits: 1,
        });
        let number = decimal_length(degrees * fmt.per_degree, usize::from(fmt.digits))
            .replace('.', &self.decimal);
        format!("{number}{}", fmt.suffix)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn for_cut_list(&self) -> Self {
        let mut fmt = self.clone();
        let digits = match self.code.as_str() {
            "mm" => 0,
            "cm" => 1,
            "in" | "ft-in" => 2,
            _ => 3,
        };
        fmt.precision = fmt.precision.max(digits);
        fmt.denominator = fmt.denominator.map(|d| d.max(32));
        fmt
    }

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
                format!("{sign}{number}{}", self.symbol)
            }
            _ => {
                let number = decimal_length(value, precision);
                let space = if matches!(self.symbol.as_str(), "" | "\"" | "'") {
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

#[cfg(not(target_arch = "wasm32"))]
impl Settings {
    fn from_native(units: Option<&formo_api::DocumentUnits>) -> Self {
        let Some(u) = units else {
            return Self::default();
        };
        Self {
            length: u.length.clone(),
            precision: u.precision.min(6),
            area: u.area.as_deref().unwrap_or("auto").into(),
            area_precision: u.area_precision,
            volume: u.volume.as_deref().unwrap_or("auto").into(),
            volume_precision: u.volume_precision.unwrap_or(3).min(6),
            angle: u.angle.as_deref().unwrap_or("deg").into(),
            angle_precision: u.angle_precision.unwrap_or(1).min(6),
            decimal: u.decimal.as_deref().unwrap_or(".").into(),
        }
    }

    fn native(&self) -> formo_api::DocumentUnits {
        formo_api::DocumentUnits {
            length: self.length.clone(),
            precision: self.precision,
            area: (self.area != "auto").then(|| self.area.clone()),
            area_precision: self.area_precision,
            volume: (self.volume != "auto").then(|| self.volume.clone()),
            volume_precision: (self.volume_precision != 3).then_some(self.volume_precision),
            angle: (self.angle != "deg").then(|| self.angle.clone()),
            angle_precision: (self.angle_precision != 1).then_some(self.angle_precision),
            decimal: (self.decimal != ".").then(|| self.decimal.clone()),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Catalog {
    fn native() -> Self {
        use formo_api::DocumentUnits as U;
        let list = |codes: &[&str]| codes.iter().map(|c| c.to_string()).collect();
        Self {
            length: list(U::LENGTHS),
            area: list(U::AREAS),
            volume: list(U::VOLUMES),
            angle: list(U::ANGLES),
            fractions: list(&FRACTIONS),
            symbols: [
                ("m", "m"),
                ("cm", "cm"),
                ("mm", "mm"),
                ("ft", "′"),
                ("in", "″"),
                ("deg", "°"),
                ("rad", "rad"),
                ("grad", "grad"),
            ]
            .into_iter()
            .chain(U::AREAS.iter().map(|&code| (code, area_unit(code).1)))
            .chain(U::VOLUMES.iter().map(|&code| (code, volume_unit(code).1)))
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn volume_unit(code: &str) -> (f64, &'static str) {
    match code {
        "cm3" => (1e-6, "cm³"),
        "l" => (1e-3, "L"),
        "in3" => (formo_api::Unit::In.metres().powi(3), "in³"),
        "ft3" => (formo_api::Unit::Ft.metres().powi(3), "ft³"),
        "yd3" => (0.9144_f64.powi(3), "yd³"),
        "gal" => (3.785411784e-3, "gal"),
        _ => (1., "m³"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn area_unit(code: &str) -> (f64, &'static str) {
    match code {
        "mm2" => (1e-6, "mm²"),
        "cm2" => (1e-4, "cm²"),
        "ha" => (1e4, "ha"),
        "ft2" => (formo_api::Unit::Ft.metres().powi(2), "ft²"),
        "in2" => (formo_api::Unit::In.metres().powi(2), "in²"),
        "yd2" => (0.9144_f64.powi(2), "yd²"),
        "acre" => (4046.8564224, "acre"),
        _ => (1., "m²"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl LengthFormat {
    fn native(code: &str, precision: u8, decimal: &str, show_unit: bool) -> Result<Self, String> {
        use formo_api::Unit;
        // Combined feet and inches use inches for bare input and the same
        // denominator table as the workbench's fractional length labels.
        let (unit, symbol) = match code {
            "m" => (Unit::M, "m"),
            "mm" => (Unit::Mm, "mm"),
            "cm" => (Unit::Cm, "cm"),
            "ft" => (Unit::Ft, "'"),
            "in" | "in-frac" | "ft-in" | "ft-in-frac" => (Unit::In, "\""),
            _ => return Err("独立版尚不支持此文件的长度单位。".into()),
        };
        Ok(Self {
            code: code.into(),
            precision: precision.min(6),
            factor: unit.metres(),
            symbol: if show_unit {
                symbol.into()
            } else {
                String::new()
            },
            decimal: decimal.into(),
            angle: None,
            denominator: code
                .ends_with("-frac")
                .then(|| [1, 4, 16, 32, 64][usize::from(precision.min(4))]),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl UnitsSnapshot {
    pub(crate) fn from_native(
        units: Option<&formo_core::model::display::Units>,
    ) -> Result<Self, String> {
        let settings = Settings::from_native(units);
        let mut length = LengthFormat::native(
            &settings.length,
            settings.precision,
            &settings.decimal,
            true,
        )?;
        let (per_degree, suffix) = match settings.angle.as_str() {
            "deg" => (1., "°"),
            "grad" => (10. / 9., " grad"),
            "rad" => (std::f64::consts::PI / 180., " rad"),
            _ => return Err("独立版尚不支持此文件的角度单位。".into()),
        };
        if !matches!(settings.decimal.as_str(), "." | ",") {
            return Err("独立版尚不支持此文件的小数分隔符。".into());
        }
        length.angle = Some(AngleFormat {
            per_degree,
            suffix,
            digits: settings.angle_precision,
        });
        let angle_hint = length.angle(45.);
        Ok(Self {
            settings,
            length,
            angle_hint,
        })
    }

    pub(super) fn label_area(&self, metres2: f64) -> String {
        let settings = &self.settings;
        let code = match settings.area.as_str() {
            "auto" => match settings.length.as_str() {
                "mm" => "mm2",
                "cm" => "cm2",
                "m" => "m2",
                s if s.starts_with("ft") => "ft2",
                _ => "in2",
            },
            code => code,
        };
        let (unit, symbol) = area_unit(code);
        let precision = settings.area_precision.unwrap_or(settings.precision).min(6);
        let value =
            decimal_length(metres2 / unit, precision as usize).replace('.', &settings.decimal);
        format!("{value} {symbol}")
    }

    pub(crate) fn dimension_format(
        &self,
        style: Option<&formo_core::model::display::DimensionStyle>,
    ) -> Result<LengthFormat, String> {
        match style {
            None => Ok(self.length.clone()),
            Some(s) => {
                LengthFormat::native(&s.units, s.decimals, &self.settings.decimal, s.show_unit)
            }
        }
    }

    fn label_volume(&self, metres3: f64) -> String {
        let settings = &self.settings;
        let code = match settings.volume.as_str() {
            "auto" => match settings.length.as_str() {
                "mm" | "cm" => "cm3",
                s if s.starts_with("ft") => "ft3",
                s if s.starts_with("in") => "in3",
                _ => "m3",
            },
            code => code,
        };
        let (unit, symbol) = volume_unit(code);
        let value = decimal_length(metres3 / unit, settings.volume_precision as usize)
            .replace('.', &settings.decimal);
        format!("{value} {symbol}")
    }

    /// A tool hint is also an instruction the user can type back. A
    /// rounded label or a fractional-inch caption may not be such an input.
    pub(super) fn through_input(&self, remaining: f64) -> Option<String> {
        use formo_core::model::display::placement_fits;
        if remaining <= 0.0001 || !placement_fits(0., remaining) {
            return None;
        }
        // Subtracting stored planes (e.g. 8 m and 7.8 m) can leave a
        // sub-micron tail. Only round a pasteable distance by less than
        // half a micron, well within the 0.05 mm through tolerance.
        const HALF_MICRON: f64 = 0.5e-6;
        let usable = |text: &str| {
            self.parse_native("length", text).is_some_and(|x| {
                placement_fits(0., x) && x < -0.0001 && (x + remaining).abs() < HALF_MICRON
            })
        };
        let label = self.length.format(-remaining);
        if usable(&label) {
            return Some(label);
        }
        // Prefer a simple millimetre input when it survives the same
        // conversion as the numeric field and still reaches the back.
        for digits in [0, 3, 6, 9] {
            let value = format!("{:.*}", digits, -1000. * remaining);
            let text = format!("{}mm", value.replace('.', &self.settings.decimal));
            if usable(&text) {
                return Some(text);
            }
        }
        None
    }

    // Preserve the exact digits and spelling. Only bare numbers need
    // the document unit, including when annotation suffixes are hidden.
    pub(super) fn typed_text(&self, kind: &str, text: &str) -> String {
        let text = text.trim();
        if text.starts_with('=')
            && let Some(result) = self.calculated_text(kind, &[self.parse_native(kind, text)])
        {
            return result;
        }
        if text
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_whitespace() || ".+-,;，；".contains(c))
        {
            if kind == "angle"
                && let Some(angle) = self.length.angle
            {
                return format!("{text}{}", angle.suffix);
            }
            if kind == "length" {
                let suffix = &self.length.symbol;
                let gap = if matches!(suffix.as_str(), "'" | "\"") {
                    ""
                } else {
                    " "
                };
                return format!("{text}{gap}{suffix}");
            }
        }
        text.to_owned()
    }

    pub(crate) fn decimal_comma(&self) -> bool {
        self.settings.decimal == ","
    }

    fn calculated_text(&self, kind: &str, values: &[Option<f64>]) -> Option<String> {
        values
            .iter()
            .map(|v| {
                let n = (*v)?;
                Some(if kind == "angle" {
                    self.length.angle(n.to_degrees())
                } else {
                    self.length.format(n)
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join(";"))
    }

    pub(crate) fn parse_native(&self, kind: &str, text: &str) -> Option<f64> {
        self.checked_measurement(kind, text).ok()
    }

    pub(super) fn scale_entry(&self, text: &str) -> Option<crate::native::calculation::Value> {
        crate::native::calculation::scale(text, self.length.factor, self.decimal_comma()).ok()
    }

    pub(crate) fn scale_readout(&self, text: &str) -> Option<String> {
        text.split([';', '；', 'x', 'X', '×'])
            .map(|field| {
                let v = self.scale_entry(&calculation_field(text, field))?;
                Some(if v.measured {
                    self.length.format(v.number)
                } else {
                    v.number.to_string().replace('.', &self.settings.decimal)
                })
            })
            .collect::<Option<Vec<_>>>()
            .map(|values| values.join(";"))
    }

    fn checked_measurement(
        &self,
        kind: &str,
        text: &str,
    ) -> Result<f64, crate::native::calculation::Issue> {
        let invalid = ("Check the measurement unit.", "请检查测量单位。");
        let bare = match kind {
            "length" => self.length.factor,
            "angle" => match self.settings.angle.as_str() {
                "rad" => 1.,
                "deg" => std::f64::consts::PI / 180.,
                "grad" => std::f64::consts::PI / 200.,
                _ => return Err(invalid),
            },
            _ => return Err(invalid),
        };
        crate::native::calculation::parse(kind, text, bare, self.decimal_comma()).map(|v| v.number)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn calculation_field<'a>(original: &str, field: &'a str) -> std::borrow::Cow<'a, str> {
    if original.trim_start().starts_with('=') && !field.trim_start().starts_with('=') {
        format!("={field}").into()
    } else {
        field.into()
    }
}

pub(super) const FRACTIONS: [&str; 5] = ["1\"", "1/4\"", "1/16\"", "1/32\"", "1/64\""];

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
    // Keep typed model distances intact until the kernel stores its points.
    values: Vec<Option<f64>>,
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
        Option<String>,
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

    #[cfg(feature = "qa-benchmark")]
    pub(super) fn units_editing_defaults(&self) -> Option<bool> {
        self.units.dialog.as_ref().map(|dialog| dialog.new_documents)
    }

    pub(super) fn open_units(&mut self, ctx: &Context) {
        if self.busy || self.units_modal() {
            return;
        }
        if self.session.is_none() {
            return;
        }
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
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(host) = self.native.as_ref() {
            dialog.defaults = Settings::from_native(host.new_document_units().as_ref());
            dialog.original_defaults = dialog.defaults.clone();
            dialog.catalog = Some(Catalog::native());
            self.refresh_unit_preview(ctx, &mut dialog);
            self.units.dialog = Some(dialog);
            return;
        }
        let Some(url) = self.session_url("unit-defaults") else {
            return;
        };
        self.refresh_unit_preview(ctx, &mut dialog);
        self.units.dialog = Some(dialog);
        self.units
            .request(ctx, api::Request::get(url), move |result| {
                Reply::Defaults(number, result)
            });
    }

    fn refresh_unit_preview(&self, ctx: &Context, dialog: &mut Dialog) {
        let settings = if dialog.new_documents {
            &dialog.defaults
        } else {
            &dialog.current
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let wire = settings.native();
            dialog.preview = match UnitsSnapshot::from_native(Some(&wire)) {
                Ok(units) => format!(
                    "{}  ·  {}\n1 m³ = {}  ·  45° = {}",
                    units.length.format(dialog.length.unwrap_or(1.)),
                    units.label_area(dialog.area.unwrap_or(1.)),
                    units.label_volume(1.),
                    units.angle_hint
                ),
                Err(message) => message,
            };
            return;
        }
        let Some(url) = self.session_url("unit-preview") else {
            return;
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
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if !self.busy && self.session.is_some() {
                let parsed = values.iter().map(|text| {
                    let field = calculation_field(&original, text);
                    let v = match self.units.document.checked_measurement(kind, &field) {
                        Ok(value) => Some(value),
                        Err((en, zh)) if field.trim_start().starts_with('=') => {
                            return Err(self.t(en, zh).to_owned());
                        }
                        Err(_) => None,
                    };
                    if kind == "length" && matches!(target, ValueTarget::Tool | ValueTarget::MoveFields)
                        && v.is_some_and(|x| !formo_core::model::display::placement_fits(0., x))
                    {
                        return Err(self.t("The entered distance cannot be stored within 0.05 mm.",
                            "输入的距离无法保证 0.05 毫米精度。").to_owned());
                    }
                    Ok(v.filter(|&x| (x as f32).is_finite()))
                }).collect::<Result<_, _>>().map(|values| Values { values });
                self.begin();
                let shown = if !matches!(target, ValueTarget::Tool) {
                    None
                } else if original.trim_start().starts_with('=') {
                    parsed.as_ref().ok().and_then(|v| self.units.document.calculated_text(kind, &v.values))
                } else {
                    Some(self.units.document.typed_text(kind, &original))
                };
                let _ = self.units.replies.0.send(Reply::Values(
                    target,
                    original,
                    self.selected.clone(),
                    self.tool,
                    shown,
                    parsed,
                ));
                ctx.request_repaint();
            }
            return;
        }
        let Some(url) = self.session_url("unit-values").filter(|_| !self.busy) else {
            return;
        };
        let options = json!({"kind":kind, "values":values});
        let selected = self.selected.clone();
        let tool = self.tool;
        self.begin();
        self.units
            .request(ctx, api::json_request(url, options), move |result| {
                Reply::Values(target, original, selected, tool, None, result)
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
                Reply::Values(target, original, selected, tool, shown, result) => {
                    self.busy = false;
                    #[cfg(not(target_arch = "wasm32"))]
                    if let ValueTarget::WalkHeight(slot) = target {
                        let value = result.ok().and_then(|values| values.values.into_iter().next().flatten());
                        self.finish_walk_height(ctx, slot, original, value.map(|x| x as f32));
                        continue;
                    }
                    if let ValueTarget::Camera(field, slot, id) = target {
                        let value = result
                            .ok()
                            .and_then(|values| values.values.into_iter().next().flatten());
                        self.finish_camera_length(ctx, field, slot, id, original, value.map(|x| x as f32));
                        continue;
                    }
                    if self.selected != selected || self.tool != tool {
                        continue;
                    }
                    let result =
                        result.map(|values| values.values.into_iter().collect::<Option<Vec<_>>>());
                    let applied = match (&target, result.as_ref()) {
                        (ValueTarget::Tool, Ok(Some(values))) => {
                            let request = self.modeling.current_request();
                            let field = self.arc_value_label(&original)
                                .or_else(|| self.value_label().map(|(label, _)| label));
                            let ok = self.finish_tool_value(ctx, &original, values);
                            if ok
                                && let Some(label) = field
                                && let Some(text) = shown
                            {
                                self.remember_value(request, label, text);
                            }
                            ok
                        }
                        (ValueTarget::MoveFields, _) if !self.can_apply_move_fields() => {
                            self.error = Some(self.hidden_motion_hint().unwrap_or_else(|| self.t(
                                "Select editable geometry to move.",
                                "请选择可编辑的几何进行移动。",
                            )).into());
                            continue;
                        }
                        (ValueTarget::MoveFields, Ok(Some(values))) if self.local_selection() => {
                            matches!(
                                self.gesture,
                                Gesture::MoveLinked { .. } | Gesture::MoveGuide { .. }
                            ) && values.len() == 3
                                && self.finish_tool_value(ctx, &original, values)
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
                        self.error = result.err().or_else(|| self.error.take()).or_else(|| {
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
        let width = chrome::dialog_width(ctx, if self.chinese { 688.0 } else { 780.0 });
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
                let title = ui.heading(self.t("Document Settings", "文档设置"));
                if width >= 540.0 {
                    let size = Vec2::new((width - title.rect.width() - 80.).max(1.), 32.);
                    let name = RichText::new(&self.document_name).color(chrome::colors(ui).muted);
                    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(name).truncate());
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel |= self
                        .icon_button(ui, "window_close", self.t("Close", "关闭"), !self.busy)
                        .clicked();
                });
            });
            ui.add_space(16.0);
            let tab_labels = [
                self.t("Units", "单位"),
                self.t("New Document Defaults", "新文档默认值"),
            ];
            let columns = width >= if self.chinese { 620.0 } else { 700.0 };
            egui::ScrollArea::vertical()
                .max_height(chrome::dialog_body_height(ctx))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if columns {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 36.0;
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 7.0;
                                unit_tabs(ui, tab_labels, &mut dialog.new_documents, 176.0);
                            });
                            ui.vertical(|ui| self.units_form(ui, &mut dialog));
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            unit_tabs(ui, tab_labels, &mut dialog.new_documents, 0.0);
                        });
                        ui.add_space(12.);
                        self.units_form(ui, &mut dialog);
                    }
                });
            chrome::dialog_footer(ui, |ui| {
                let changed = dialog.current != self.units.document.settings
                    || dialog.defaults != dialog.original_defaults;
                let button = ui.add_enabled(
                    !self.busy && changed && dialog.catalog.is_some(),
                    chrome::dialog_primary(self.t("Apply", "应用")),
                );
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new("qa-units-apply"), button.rect.center())
                });
                apply |= button.clicked();
                cancel |= ui
                    .add_enabled(
                        !self.busy,
                        chrome::dialog_secondary(self.t("Cancel", "取消"))
                            .min_size(Vec2::new(100.0, 40.0)),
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
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                if dialog.defaults != dialog.original_defaults {
                    let defaults =
                        (dialog.defaults != Settings::default()).then(|| dialog.defaults.native());
                    if let Err(error) = self.save_unit_defaults(defaults) {
                        dialog.error = Some(format!(
                            "{} {error}",
                            self.t("Could not save unit defaults.", "无法保存新文档默认单位。")
                        ));
                        self.units.dialog = Some(dialog);
                        return;
                    }
                }
                if let Some(settings) = document {
                    self.edit(ctx, json!({"op":"units_set","settings":settings.native()}));
                }
                return;
            }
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
            ui.colored_label(ui.visuals().error_fg_color, error);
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
            ui.spacing_mut().interact_size.y = 38.0;
            let label = if self.chinese { 60. } else { 76. };
            let precision = precision_width(self.chinese);
            let column = (ui.available_width() - label - precision - 28.).max(72.);
            let caption = |ui: &mut Ui, name: &str| {
                let size = Vec2::new(label, 38.);
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_size(size);
                    ui.label(RichText::new(name).color(chrome::colors(ui).muted));
                });
            };
            egui::Grid::new("document unit fields")
                .num_columns(3)
                .spacing(Vec2::new(14.0, 12.0))
                .show(ui, |ui| {
                    caption(ui, self.t("Length", "长度"));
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
                    caption(ui, self.t("Area", "面积"));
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
                        .width(precision)
                        .selected_text(precision_text(
                            settings.area_precision.unwrap_or(fallback),
                            self.chinese,
                        ))
                        .show_ui(ui, |ui| {
                            ui.set_min_width(if self.chinese { 116.0 } else { 168.0 });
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
                    caption(ui, self.t("Volume", "体积"));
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
                    caption(ui, self.t("Angle", "角度"));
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
                    caption(ui, self.t("Decimal", "小数点"));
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
            if self.is_native() || dialog.length.is_some() || dialog.area.is_some() {
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.;
                    caption(ui, self.t("Preview", "预览"));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for line in dialog.preview.lines() {
                            ui.add(egui::Label::new(line).wrap());
                        }
                    });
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
        let _combo = chrome::combo_box(("unit", id))
            .width(width)
            .truncate()
            .selected_text(name(value))
            .show_ui(ui, |ui| {
                // The popup must also fit long choices in a narrow document dialog.
                ui.set_min_width(if self.chinese { 204.0 } else { 312.0 });
                if auto {
                    chrome::combo_option(ui, value, "auto".into(), name("auto"));
                }
                for code in choices {
                    let _option = chrome::combo_option(ui, value, code.clone(), name(code));
                    #[cfg(feature = "qa-benchmark")]
                    if id == "length" {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(format!("qa-units-{code}")),
                                _option.rect.center(),
                            )
                        });
                    }
                }
            });
        #[cfg(feature = "qa-benchmark")]
        if id == "length" {
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("qa-units-length"),
                    _combo.response.rect.center(),
                )
            });
        }
    }
}

fn unit_tabs(ui: &mut Ui, labels: [&str; 2], defaults: &mut bool, width: f32) {
    let inset = chrome::SELECTION_LABEL_INSET;
    let captions = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.to_owned(), FontId::proportional(16.0), chrome::colors(ui).ink)
    });
    let widest = captions
        .iter()
        .map(|text| text.size().x + 2.0 * inset)
        .fold(width, f32::max);
    for ((is_default, name), text) in [false, true].into_iter().zip(labels).zip(captions) {
        let selected = *defaults == is_default;
        let width = if width > 0.0 {
            widest
        } else {
            text.size().x + 2.0 * inset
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
            ui.painter().add(chrome::horizontal_control_background(
                &response,
                response.rect,
                selected,
            ));
        } else {
            ui.painter().add(chrome::list_row_background(&response, selected));
        }
        ui.painter().galley(
            response.rect.left_center() + Vec2::new(inset, -text.size().y / 2.0),
            text,
            chrome::colors(ui).ink,
        );
        #[cfg(feature = "qa-benchmark")]
        if is_default {
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-units-defaults"), response.rect.center())
            });
        }
        if response.clicked() {
            *defaults = is_default;
        }
    }
}

fn precision_width(chinese: bool) -> f32 {
    if chinese { 88.0 } else { 108.0 }
}

fn precision_text(places: u8, chinese: bool) -> String {
    if chinese {
        format!("{places} 位")
    } else if places == 1 {
        "1 place".to_owned()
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
        .width(precision_width(chinese))
        .selected_text(label((*precision).min(max)))
        .show_ui(ui, |ui| {
            ui.set_min_width(if chinese { 104.0 } else { 120.0 });
            for places in 0..=max {
                chrome::combo_option(ui, precision, places, label(places));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn document_units_align_labels_and_keep_actions_visible() {
        use egui::{FullOutput, Pos2, RawInput, Rect, Shape};

        for (cn, labels) in [
            (true, ["长度", "面积", "体积", "角度", "小数点", "预览"]),
            (false, ["Length", "Area", "Volume", "Angle", "Decimal", "Preview"]),
        ] {
            let ctx = Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = Workbench::build(&cc, "native:".into()).unwrap();
            app.native = Some(Default::default());
            app.session = Some("test".into());
            app.chinese = cn;
            app.open_units(&ctx);
            for (w, h) in [(1480., 820.), (1280., 720.), (540., 640.)] {
                let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
                let mut output = FullOutput::default();
                for _ in 0..4 {
                    let raw = RawInput { screen_rect: Some(screen), ..Default::default() };
                    output = ctx.run(raw, |ctx| app.units_dialog_ui(ctx));
                }
                let locate = |label: &str| {
                    let item = output.shapes.iter().find(|s| {
                        matches!(&s.shape, Shape::Text(t) if t.galley.text() == label)
                    }).unwrap_or_else(|| panic!("missing {label} at {w}"));
                    let bounds = item.shape.visual_bounding_rect();
                    assert!(item.clip_rect.intersect(screen).expand(1.).contains_rect(bounds),
                        "{label} clipped at {w}, bounds {bounds:?} clip {:?}", item.clip_rect);
                    bounds.left()
                };
                let left = locate(labels[0]);
                for label in labels {
                    let x = locate(label);
                    assert!((left - x).abs() <= 1., "{label} at {x}, expected {left}");
                }
                let tab = locate(if cn { "新文档默认值" } else { "New Document Defaults" });
                if w >= 1280. {
                    assert!(tab < left);
                }
                let preview = &app.units.dialog.as_ref().unwrap().preview;
                for line in preview.lines() {
                    assert!(locate(line) > left);
                }
                locate(if cn { "应用" } else { "Apply" });
                locate(if cn { "取消" } else { "Cancel" });
            }
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn native_document_units_catalog_conversions_and_input() {
        let catalog = Catalog::native();
        for length in catalog.length {
            let settings = Settings {
                length,
                decimal: ",".into(),
                ..Settings::default()
            };
            let wire = settings.native();
            assert!(wire.supported());
            assert!(Settings::from_native(Some(&wire)) == settings);
            let units = UnitsSnapshot::from_native(Some(&wire)).unwrap();
            assert_eq!(units.parse_native("length", "125 mm"), Some(0.125));
            assert_eq!(
                units.parse_native("length", "2,5"),
                Some(2.5 * units.length.factor)
            );
        }
        for (volume, m3, want) in [
            ("auto", 0.001, "1000,000 cm³"),
            ("cm3", 0.000001, "1,000 cm³"),
            ("m3", 1., "1,000 m³"),
            ("l", 1., "1000,000 L"),
            ("ft3", 0.028316846592, "1,000 ft³"),
            ("in3", 0.000016387064, "1,000 in³"),
            ("yd3", 0.764554857984, "1,000 yd³"),
            ("gal", 0.003785411784, "1,000 gal"),
        ] {
            let wire = Settings {
                volume: volume.into(),
                length: "mm".into(),
                decimal: ",".into(),
                ..Settings::default()
            }
            .native();
            assert!(wire.supported());
            assert_eq!(
                UnitsSnapshot::from_native(Some(&wire))
                    .unwrap()
                    .label_volume(m3),
                want
            );
        }
        for (angle, want) in [
            ("deg", "90,000°"),
            ("grad", "100,000 grad"),
            ("rad", "1,571 rad"),
        ] {
            let wire = Settings {
                angle: angle.into(),
                decimal: ",".into(),
                angle_precision: 3,
                ..Settings::default()
            }
            .native();
            let units = UnitsSnapshot::from_native(Some(&wire)).unwrap();
            assert_eq!(units.length.angle(90.), want);
            assert!(
                (units.parse_native("angle", want).unwrap() - std::f64::consts::FRAC_PI_2).abs()
                    < 0.0005
            );
        }
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn native_leader_area_uses_document_settings() {
        for (length, area, m2, want) in [
            ("mm", "auto", 0.000012, "12,0 mm²"),
            ("ft-in-frac", "auto", 0.09290304, "1,0 ft²"),
            ("cm", "ha", 15000., "1,5 ha"),
            ("m", "acre", 4046.8564224, "1,0 acre"),
        ] {
            let wire=serde_json::from_value(serde_json::json!({"length":length,"precision":2,"area":area,"area_precision":1,"decimal":","})).unwrap();
            assert_eq!(
                UnitsSnapshot::from_native(Some(&wire))
                    .unwrap()
                    .label_area(m2),
                want
            );
        }
    }
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn opening_through_hint_round_trips_at_coarse_display_precision() {
        for (code, precision, separator) in [
            ("m", 2, "."),
            ("cm", 0, ","),
            ("ft-in-frac", 2, "."),
            ("mm", 1, ","),
        ] {
            let wire = serde_json::from_value(
                serde_json::json!({"length":code,"precision":precision,"decimal":separator}),
            )
            .unwrap();
            let units = UnitsSnapshot::from_native(Some(&wire)).unwrap();
            for depth in [0.124_f64, 0.124375, 0.0002, 0.2] {
                let hint = units.through_input(depth).unwrap();
                let input = units
                    .parse_native("length", &hint)
                    .unwrap_or_else(|| panic!("invalid hint {hint}"));
                assert_eq!(input as f32, -(depth as f32), "{code} {depth} {hint}");
            }
            // A coarse label can alias a distinct depth in viewport f32.
            let depth = 1024.00003;
            let hint = units.through_input(depth).unwrap();
            let typed = units.parse_native("length", &hint).unwrap();
            assert!((typed + depth).abs() < 0.0000005, "{hint}");
            assert!(units.through_input(2048.0001).is_none());
            assert!(units.through_input(0.0001).is_none());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn opening_tip_survives_subtracting_stored_offsets() {
        let wall = 8. - f64::from(7.8_f32);
        for (code, separator) in [("m", "."), ("mm", ","), ("ft-in-frac", ".")] {
            let wire = serde_json::from_value(
                serde_json::json!({"length":code,"precision":2,"decimal":separator}),
            )
            .unwrap();
            let units = UnitsSnapshot::from_native(Some(&wire)).unwrap();
            let tip = units.through_input(wall).unwrap();
            let parsed = units.parse_native("length", &tip).unwrap();
            assert_eq!(parsed as f32, -0.2_f32, "{tip}");
            let other = wall + 0.000002;
            let label = units.through_input(other).unwrap();
            let n = units.parse_native("length", &label).unwrap();
            assert_ne!(n as f32, -0.2_f32, "{label}");
            assert!((f64::from(n as f32) + other).abs() < 0.0000005, "{label}");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn opening_paste_the_hint_and_verify_the_hole_through_both_skins() {
        use formo_core::model::{Access, Document, display::DrawingCache};
        use serde_json::{Value, json};
        let mut doc = Document::default();
        let mut example: Value =
            serde_json::from_str(include_str!("../../../examples/model/window-niche.json"))
                .unwrap();
        let steps = example["steps"].as_array_mut().unwrap();
        steps.truncate(6);
        steps[5]["edit"]["distance"] = json!(-76);
        example["base"] = json!(doc.status().revision);
        let created =
            json!(doc.execute_json(Access::OWNER, &serde_json::to_vec(&example).unwrap()));
        assert_eq!(created["ok"], true, "{created}");
        let target = json!({"id":created["events"][0]["changes"]["created"][0]});
        let stored = doc.export_fm();
        let drawing = doc.drawing(&mut DrawingCache::default()).unwrap();
        let cap = drawing.definitions[0].opening().unwrap().panel.unwrap();
        assert!((cap.depth - 0.124).abs() < 0.000001);
        for code in ["m", "ft-in-frac", "cm"] {
            let wire =
                serde_json::from_value(json!({"length":code,"precision":2,"decimal":","})).unwrap();
            let units = UnitsSnapshot::from_native(Some(&wire)).unwrap();
            let label = units.through_input(cap.depth).unwrap();
            if code == "m" {
                assert_eq!(label, "-124mm");
            }
            let input = units.parse_native("length", &label).unwrap();
            let mut restored = Document::from_fm(&stored).unwrap();
            let steps = json!({"version":1,"unit":"m","action":"apply","base":restored.status().revision,
            "steps":[{"op":"edit_topology","target":target,"expected":created["results"][5]["handle"],
                "edit":{"kind":"pull_face","face":cap.face,"distance":input}},
            {"op":"cast_rays","targets":[target],"rays":[
                {"origin":[0.6,-0.5,1.7],"direction":[0,1,0]},
                {"origin":[0.6,0.5,1.7],"direction":[0,-1,0]}
            ]}]});
            let res =
                json!(restored.execute_json(Access::OWNER, &serde_json::to_vec(&steps).unwrap()));
            assert_eq!(res["ok"], true, "{label} {res}");
            assert_eq!(res["results"][1]["items"], json!([null, null]));
        }
    }

    #[test]
    fn live_labels_follow_wire_units_rounding_and_decimal_separator() {
        let format = LengthFormat {
            code: "cm".into(),
            factor: 0.01,
            symbol: "cm".into(),
            precision: 1,
            decimal: ",".into(),
            denominator: None,
            angle: None,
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
            angle: None,
        };
        assert_eq!(fraction.format(1.5 * 0.0254), "0'1 1/2\"");
        assert_eq!(fraction.format(11.99 * 0.0254), "1'0\"");
        assert_eq!(fraction.format(-25.5 * 0.0254), "-2'1 1/2\"");
    }
}
