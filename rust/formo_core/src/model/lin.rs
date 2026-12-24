// SPDX-License-Identifier: GPL-3.0-or-later
//! Project line types. Signed pieces in paper millimetres are authoritative.
use super::{fail, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub type Library = BTreeMap<String, Arc<Definition>>;
pub type Colors = BTreeMap<formo_api::LineType, [f64; 3]>;

/// A line type belongs to the project. Any number of layers can use it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styles {
    pub custom: Library,
    pub colors: Colors,
}

impl Styles {
    pub fn color(&self, layer: &formo_api::Layer) -> Option<[f64; 3]> {
        match &layer.lin {
            Some(key) => self.custom.get(key)?.color,
            None => self.colors.get(&layer.linetype).copied(),
        }
    }
    pub(super) fn has_colors(&self) -> bool {
        !self.colors.is_empty() || self.custom.values().any(|d| d.color.is_some())
    }
    pub(super) fn set_color(
        &mut self,
        layer: &formo_api::Layer,
        rgb: Option<[f64; 3]>,
    ) -> Result<()> {
        if rgb.is_some_and(|v| !valid_color(v)) {
            return fail("lin", "Use RGB values from zero to one.");
        }
        if let Some(key) = &layer.lin {
            let Some(def) = self.custom.get_mut(key) else {
                return fail("lin", "Unknown line type.");
            };
            Arc::make_mut(def).color = rgb;
        } else if let Some(color) = rgb {
            self.colors.insert(layer.linetype, color);
        } else {
            self.colors.remove(&layer.linetype);
        }
        Ok(())
    }
}

pub(super) fn valid_color(rgb: [f64; 3]) -> bool {
    rgb.into_iter().all(|x| (0.0..=1.0).contains(&x))
}

const MAX_TYPES: usize = 500;
pub use formo_api::line_types::{drawn_dashes, valid_pieces, MAX_PIECES};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub label: String,
    pub pattern: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_at: Option<usize>,
}

impl Definition {
    pub fn lettering(&self) -> Option<formo_api::LineLettering> {
        Some(formo_api::LineLettering {
            text: self.text.clone()?,
            size: self.text_size?,
            at: self.text_at?,
        })
    }
    fn valid_words(&self) -> bool {
        match (&self.text, self.text_size, self.text_at) {
            (None, None, None) => true,
            (Some(text), Some(size), Some(at)) => {
                valid_text(text, 24)
                    && !text.contains([',', '"', '[', ']'])
                    && (0.5..=20.).contains(&size)
                    && self.pattern.get(at).is_some_and(|v| *v < 0.)
            }
            _ => false,
        }
    }
    /// Center of the specified gap and repeat length in paper millimetres.
    /// Match the shader's rotated, joined runs including the minimum dot size.
    pub fn text_spacing(&self) -> Option<(f32, f32)> {
        let at = self.text_at?;
        let first = self.pattern.iter().position(|v| *v >= 0.)?;
        let runs = drawn_dashes(&self.pattern);
        let mut run = 0;
        let mut within = 0.;
        for index in (first..self.pattern.len()).chain(0..first) {
            let v = self.pattern[index];
            if (run % 2 == 0) != (v >= 0.) {
                run += 1;
                within = 0.;
            }
            if index == at {
                let center = runs[..run].iter().sum::<f32>() + within + v.abs() as f32 * 0.5;
                return Some((center, runs.iter().sum()));
            }
            within += v.abs() as f32;
        }
        None
    }
}

fn read_row(body: &str, label: &str, millimetres: bool) -> Option<Definition> {
    let mut pattern = Vec::new();
    let mut lettering = None;
    let mut tail = body;
    while !tail.is_empty() {
        tail = tail.trim_start();
        if let Some(text) = tail.strip_prefix('[') {
            if lettering.is_some() {
                return None;
            }
            let (spec, rest) = text.split_once(']')?;
            let mut args = spec.split(',').map(str::trim);
            let words = args.next()?.strip_prefix('"')?.strip_suffix('"')?;
            if !valid_text(words, 24) {
                return None;
            }
            let mut size = None;
            for item in args {
                if item.eq_ignore_ascii_case("STANDARD") {
                    continue;
                }
                let (key, value) = item.split_once('=')?;
                let v = value.trim().parse::<f64>().ok()?;
                if !v.is_finite() {
                    return None;
                }
                match key.trim().to_ascii_uppercase().as_str() {
                    "S" if size.is_none() => size = Some(v),
                    "R" if v == 0. => {}
                    // Qt centers the text in the gap regardless of CAD offsets.
                    "X" | "Y" => {}
                    _ => return None,
                }
            }
            let at = pattern.len().checked_sub(1)?;
            let left = pattern[at];
            let rest = rest.trim_start().strip_prefix(',')?;
            let (right, more) = rest
                .split_once(',')
                .map_or((rest, None), |(a, b)| (a, Some(b)));
            let right = right.trim().parse::<f64>().ok()?;
            if !(left < 0. && right < 0.) {
                return None;
            }
            pattern[at] = left + right;
            lettering = Some(formo_api::LineLettering {
                text: words.to_owned(),
                size: size.unwrap_or(0.1),
                at,
            });
            tail = more.unwrap_or("");
        } else {
            if pattern.len() >= MAX_PIECES {
                return None;
            }
            let (piece, more) = tail
                .split_once(',')
                .map_or((tail, None), |(a, b)| (a, Some(b)));
            pattern.push(piece.trim().parse::<f64>().ok()?);
            tail = more.unwrap_or("");
        }
    }
    if body.trim_end().ends_with(',') {
        return None;
    }
    if !millimetres && pattern.iter().all(|v| v.abs() <= 1.) {
        for v in &mut pattern {
            *v = (*v * 25.4 * 10000.).round_ties_even() / 10000.;
        }
        if let Some(spec) = &mut lettering {
            spec.size = (spec.size * 25.4 * 1000.).round_ties_even() / 1000.;
        }
    }
    let d = Definition {
        label: label.into(),
        pattern,
        color: None,
        text_size: lettering.as_ref().map(|s| s.size),
        text_at: lettering.as_ref().map(|s| s.at),
        text: lettering.map(|s| s.text),
    };
    (valid_pieces(&d.pattern) && d.valid_words()).then_some(d)
}

fn valid_text(s: &str, n: usize) -> bool {
    !s.is_empty()
        && s.trim() == s
        && !s.contains(";;")
        && s.chars().count() <= n
        && !s.chars().any(char::is_control)
}
fn valid_key(key: &str) -> bool {
    valid_text(key, 64) && !key.contains(',')
}

pub(super) fn validate(lib: &Library) -> Result<()> {
    if lib.len() > MAX_TYPES
        || lib.iter().any(|(key, d)| {
            !valid_key(key)
                || !valid_text(&d.label, 120)
                || !valid_pieces(&d.pattern)
                || !d.valid_words()
                || d.color.is_some_and(|c| !valid_color(c))
        })
    {
        return fail(
            "lin",
            "Check line type names, dash sequences and the 500 line type limit.",
        );
    }
    Ok(())
}

pub(super) fn define(
    key: String,
    pieces: Vec<f64>,
    lettering: Option<formo_api::LineLettering>,
    previous: &Library,
) -> Result<Library> {
    let label = previous
        .get(&key)
        .map_or_else(|| key.clone(), |old| old.label.clone());
    let lib = Library::from([(
        key,
        Arc::new(Definition {
            label,
            pattern: pieces,
            text_size: lettering.as_ref().map(|s| s.size),
            text_at: lettering.as_ref().map(|s| s.at),
            text: lettering.map(|s| s.text),
            color: None,
        }),
    )]);
    validate(&lib)?;
    Ok(lib)
}

pub(super) fn parse(text: &str) -> Result<(Library, Vec<String>)> {
    if text.len() > super::pat::MAX_BYTES * 2 || text.chars().count() > super::pat::MAX_BYTES {
        return fail("lin", "Choose a LIN file of at most 4 MiB.");
    }
    let text = text.trim_start_matches('\u{feff}');
    let millimetres = text
        .lines()
        .any(|s| s.trim().eq_ignore_ascii_case(";%UNITS=MM"));
    let mut header = None;
    let mut found = Library::new();
    let mut skipped = vec![];
    for line in text.lines() {
        let line = line.split(";;").next().unwrap_or_default().trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(title) = line.strip_prefix('*') {
            let (name, label) = title.split_once(',').unwrap_or((title, title));
            let key = name.trim();
            let label = if label.trim().is_empty() {
                key
            } else {
                label.trim()
            };
            if !valid_key(key) || !valid_text(label, 120) {
                return fail("lin", "Invalid line type name or description.");
            }
            header = Some((key, label));
            continue;
        }
        let Some((key, label)) = header.take() else {
            continue;
        };
        let body = line
            .strip_prefix(['A', 'a'])
            .map_or(line, |row| row.trim_start().strip_prefix(',').unwrap_or(""));
        if let Some(def) = read_row(body, label, millimetres) {
            found.insert(key.into(), Arc::new(def));
        } else {
            skipped.push(key.to_owned());
        }
        if found.len() > MAX_TYPES || skipped.len() > MAX_TYPES {
            return fail("lin", "Too many LIN entries.");
        }
    }
    if found.is_empty() {
        return fail(
            "lin",
            "No usable line type. Check lengths and text. External shapes are unsupported.",
        );
    }
    Ok((found, skipped))
}

pub(super) fn export(lib: &Library) -> Result<String> {
    use std::fmt::Write;
    if lib.is_empty() {
        return fail("lin", "No project line types to export.");
    }
    let mut text = String::from(";; FORMO line types\n;%UNITS=MM\n");
    for (key, def) in lib {
        write!(text, "*{key},{}\nA", def.label).unwrap();
        let lettering = def.lettering();
        for (i, value) in def.pattern.iter().enumerate() {
            if let Some(word) = lettering.as_ref().filter(|w| w.at == i) {
                let half = value / 2.;
                let x = -0.34 * word.size * word.text.chars().count() as f64;
                let y = -word.size * 0.5;
                write!(
                    text,
                    ",{half},[\"{}\",STANDARD,S={},R=0,X={x},Y={y}],{half}",
                    word.text, word.size
                )
                .unwrap();
            } else {
                write!(text, ",{value}").unwrap();
            }
        }
        text.push('\n');
        if text.len() > super::pat::MAX_BYTES {
            return fail("lin", "The LIN export exceeds 4 MiB.");
        }
    }
    let (back, skipped) = parse(&text)?;
    // LIN carries only the dash definition. Fixed RGB is project data in FM.
    if !skipped.is_empty()
        || back.len() != lib.len()
        || lib.iter().any(|(key, d)| {
            back.get(key).is_none_or(|item| {
                item.label != d.label
                    || item.pattern != d.pattern
                    || item.lettering() != d.lettering()
            })
        })
    {
        return fail("lin", "Cannot preserve every line type in LIN.");
    }
    Ok(text)
}
