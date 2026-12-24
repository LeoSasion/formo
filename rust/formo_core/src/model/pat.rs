// SPDX-License-Identifier: GPL-3.0-or-later
//! Project-local PAT definitions. All distances are paper millimetres.
use super::{fail, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub type Library = BTreeMap<String, Arc<Pattern>>;
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_PATTERNS: usize = 512;
const MAX_FAMILIES: usize = 64;
const MAX_DASHES: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub label: String,
    pub families: Vec<Family>,
}

/// Angle, origin X/Y, row shift, signed spacing, signed dash lengths.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Family(pub f64, pub f64, pub f64, pub f64, pub f64, pub Vec<f64>);

impl Family {
    fn valid(&self) -> bool {
        let Self(angle, x, y, shift, pitch, dashes) = self;
        (0.0..360.).contains(angle)
            && [x, y, shift, pitch]
                .into_iter()
                .chain(dashes)
                .all(|v| v.abs() <= 1e8)
            && pitch.abs() >= 0.05
            && dashes.len() <= MAX_DASHES
            && (dashes.is_empty() || dashes.iter().any(|v| *v >= 0.))
    }
}
fn valid_name(s: &str, n: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= n && !s.chars().any(char::is_control)
}
pub(super) fn validate(lib: &Library) -> Result<()> {
    if lib.len() > MAX_PATTERNS
        || lib.values().map(|p| p.families.len()).sum::<usize>() > 4096
        || lib.iter().any(|(key, p)| {
            !valid_name(key, 64)
                || !valid_name(&p.label, 120)
                || p.families.is_empty()
                || p.families.len() > MAX_FAMILIES
                || !p.families.iter().all(Family::valid)
        })
    {
        return fail("pat", "Invalid or oversized PAT library.");
    }
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_BYTES {
        return fail("pat", "Choose a PAT file of at most 4 MiB.");
    }
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    })
}

pub(super) fn parse(text: &str) -> Result<Library> {
    // A Latin-1 file may expand to two UTF-8 bytes per input byte.
    if text.len() > MAX_BYTES * 2 || text.chars().count() > MAX_BYTES {
        return fail("pat", "Choose a PAT file of at most 4 MiB.");
    }
    let text = text.trim_start_matches('\u{feff}');
    let inches = text.lines().any(|line| {
        line.split(';').skip(1).any(|note| {
            note.chars()
                .filter(|c| !c.is_whitespace())
                .take("%UNITS=INCH".len())
                .collect::<String>()
                .eq_ignore_ascii_case("%UNITS=INCH")
        })
    });
    let factor = if inches { 25.4 } else { 1. };
    let mut raw = BTreeMap::new();
    let mut current = None;
    let mut total = 0;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if let Some(title) = line.strip_prefix('*') {
            let (key, label) = title.split_once(',').unwrap_or((title, title));
            let key = key.trim();
            let label = if label.trim().is_empty() {
                key
            } else {
                label.trim()
            };
            if key.is_empty() {
                current = None;
                continue;
            }
            if !valid_name(key, 64)
                || !valid_name(label, 120)
                || (!raw.contains_key(key) && raw.len() >= MAX_PATTERNS)
            {
                return fail(
                    "pat",
                    "Check pattern names, labels and the 512-pattern limit.",
                );
            }
            current = Some(raw.entry(key.to_owned()).or_insert_with(|| Pattern {
                label: label.to_owned(),
                families: vec![],
            }));
            continue;
        }
        let Some(p) = current.as_deref_mut() else {
            continue;
        };
        let Ok(v) = line
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(6 + MAX_DASHES)
            .map(str::parse::<f64>)
            .collect::<std::result::Result<Vec<_>, _>>()
        else {
            continue;
        };
        let [angle, x, y, shift, pitch, dashes @ ..] = v.as_slice() else {
            continue;
        };
        if dashes.len() > MAX_DASHES || p.families.len() >= MAX_FAMILIES || total >= 4096 {
            return fail("pat", "Too many PAT lines or dash entries.");
        }
        let row = Family(
            angle.rem_euclid(360.),
            x * factor,
            y * factor,
            shift * factor,
            pitch * factor,
            dashes.iter().map(|d| d * factor).collect(),
        );
        if row.valid() {
            p.families.push(row);
            total += 1;
        }
    }
    let lib: Library = raw
        .into_iter()
        .filter(|(_, p)| !p.families.is_empty())
        .map(|(k, p)| (k, Arc::new(p)))
        .collect();
    if lib.is_empty() {
        return fail("pat", "No usable pattern in this PAT file.");
    }
    Ok(lib)
}

// The fixed portion is the old editor's actual line-only exchange table.
// Project rows use round-trip decimals. Never sanitize two names into one.
pub(super) fn export(project: &Library) -> Result<String> {
    use std::fmt::Write;
    let mut text = include_str!("builtin.pat").replace("\r\n", "\n");
    let mut expected = parse(&text)?;
    for (key, pattern) in project {
        if let Some(builtin) = expected.get(key) {
            if builtin == pattern {
                continue;
            }
            return fail(
                "pat",
                "A project pattern conflicts with a built-in PAT name.",
            );
        }
        expected.insert(key.clone(), pattern.clone());
        writeln!(text, "*{key}, {}", pattern.label).unwrap();
        for Family(angle, x, y, shift, pitch, dashes) in &pattern.families {
            write!(text, "{angle}, {x}, {y}, {shift}, {pitch}").unwrap();
            for dash in dashes {
                write!(text, ", {dash}").unwrap();
            }
            text.push('\n');
            if text.len() > MAX_BYTES {
                return fail("pat", "The combined PAT file exceeds 4 MiB.");
            }
        }
    }
    if parse(&text)? != expected {
        return fail(
            "pat",
            "These pattern names or line families cannot round-trip through PAT.",
        );
    }
    Ok(text)
}

// PAT lines are view ink. Clip them to the *final* cap triangles so holes,
// oblique cuts and every other face of a section box stay open. The global
// lattice (including the signed row shift) keeps dash phase across triangles.
pub(super) struct InkBudget {
    pub work: usize,
}

impl InkBudget {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.work = self.work.checked_sub(n).ok_or_else(|| {
            formo_api::Failure::new(
                "display_limit",
                "The PAT is too dense for this cut. Increase its scale.",
            )
        })?;
        Ok(())
    }
}

type Point = [f32; 3];

impl Pattern {
    pub(super) fn strokes(
        &self,
        caps: &[(formo_api::SectionFill, [Point; 3])],
        basis: formo_api::Frame,
        hatch: formo_api::LayerHatch,
        budget: &mut InkBudget,
        remaining: &mut usize,
    ) -> Result<Vec<[Point; 2]>> {
        let mut ink = Vec::new();
        let unit = hatch.scale
            * if hatch.on_paper == Some(false) {
                0.1
            } else {
                0.05
            };
        let (sr, cr) = hatch.angle.to_radians().sin_cos();
        for Family(angle, x, y, shift, spacing, dashes) in &self.families {
            let (s, c) = angle.to_radians().sin_cos();
            let pitch = spacing.abs();
            let period = dashes.iter().map(|d| d.abs()).sum::<f64>();
            let shift = shift * spacing.signum();
            budget.charge(caps.len())?;
            for &(_, tri) in caps {
                let uv = tri.map(|p| {
                    let [a, b, _] = basis.apply(p.map(f64::from));
                    let u = (a * cr + b * sr) / unit - x;
                    let v = (b * cr - a * sr) / unit - y;
                    [u * c + v * s, (v * c - u * s) / pitch]
                });
                let rows = uv.map(|p| p[1]);
                let low = rows.into_iter().fold(f64::INFINITY, f64::min).ceil();
                let high = rows.into_iter().fold(f64::NEG_INFINITY, f64::max).floor();
                if high < low {
                    continue;
                }
                let count = (high - low + 1.) as usize;
                budget.charge(count)?;
                for k in 0..count {
                    let row = low + k as f64;
                    let mut lo = (f64::INFINITY, [0.; 3]);
                    let mut hi = (f64::NEG_INFINITY, [0.; 3]);
                    for i in 0..3 {
                        let j = (i + 1) % 3;
                        let ([a, b], [u, v]) = (uv[i], uv[j]);
                        if b == v || row < b.min(v) || row > b.max(v) {
                            continue;
                        }
                        let t = (row - b) / (v - b);
                        let at = a + t * (u - a);
                        let p = std::array::from_fn(|axis| {
                            let start = f64::from(tri[i][axis]);
                            start + t * (f64::from(tri[j][axis]) - start)
                        });
                        if at < lo.0 {
                            lo = (at, p);
                        }
                        if at > hi.0 {
                            hi = (at, p);
                        }
                    }
                    let span = hi.0 - lo.0;
                    if span <= 1e-10 {
                        continue;
                    }
                    let point = |d: f64| {
                        std::array::from_fn(|i| (lo.1[i] + (hi.1[i] - lo.1[i]) * (d / span)) as f32)
                    };
                    let mut emit = |a: f64, b: f64| -> Result<()> {
                        let a = a.max(0.);
                        let b = b.min(span);
                        if a < b {
                            let segment = [point(a), point(b)];
                            if segment[0] != segment[1] {
                                if *remaining == 0 {
                                    return fail(
                                        "display_limit",
                                        "The PAT exceeds the viewport edge budget.",
                                    );
                                }
                                *remaining -= 1;
                                ink.push(segment);
                            }
                        }
                        Ok(())
                    };
                    if period <= 1e-9 {
                        emit(0., span)?;
                        continue;
                    }
                    let phase = (lo.0 - row * shift.rem_euclid(period)).rem_euclid(period);
                    let cycles = ((span + phase) / period).ceil() as usize;
                    budget.charge(cycles.saturating_mul(dashes.len()))?;
                    for cycle in 0..cycles {
                        let mut at = cycle as f64 * period - phase;
                        for &dash in dashes {
                            if dash > 0. {
                                emit(at, at + dash)?;
                            } else if dash == 0. {
                                // A short ink mark, bounded by the repeat and cut.
                                let r = 0.08_f64.min(period / 4.);
                                emit(at - r, at + r)?;
                            }
                            at += dash.abs();
                        }
                    }
                }
            }
        }
        Ok(ink)
    }
}
