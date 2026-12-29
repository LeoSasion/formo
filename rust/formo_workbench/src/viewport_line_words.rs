// SPDX-License-Identifier: GPL-3.0-or-later
//! Lettering is a display overlay. It never participates in bounds, picks,
//! inference, user geometry, transform handles or document history.
use super::{Geometry, Vec3, Vertex};
use formo_core::model::lin::Definition;
use std::collections::HashMap;

const METRES_PER_MM: f32 = 0.05;
const MAX_VERTICES: usize = 131_072;

struct Stamp {
    contours: Vec<Vec<[f32; 2]>>,
    vertices: usize,
    half_width: f32,
    offset: f32,
    period: f32,
}

fn stamp(def: &Definition) -> Option<Stamp> {
    let word = def.lettering()?;
    let (offset, period) = def.text_spacing()?;
    let glyphs = crate::app::line_glyphs(&word.text).ok()?;
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    let mut vertices = 0;
    for row in glyphs.iter().flat_map(|g| &g.contours) {
        vertices += row.len() * 2;
        for p in row {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
    }
    if vertices == 0 || hi[0] <= lo[0] || hi[1] <= lo[1] {
        return None;
    }
    let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let sy = word.size / (hi[1] - lo[1]);
    let sx = sy.min(0.92 * def.pattern[word.at].abs() / (hi[0] - lo[0]));
    let contours = glyphs
        .into_iter()
        .flat_map(|g| g.contours)
        .map(|row| {
            row.into_iter()
                .map(|p| {
                    [
                        ((p[0] - center[0]) * sx) as f32 * METRES_PER_MM,
                        ((p[1] - center[1]) * sy) as f32 * METRES_PER_MM,
                    ]
                })
                .collect()
        })
        .collect();
    Some(Stamp {
        contours,
        vertices,
        half_width: ((hi[0] - center[0]) * sx) as f32 * METRES_PER_MM,
        offset: offset * METRES_PER_MM,
        period: period * METRES_PER_MM,
    })
}

pub(super) fn append(geometry: &mut Geometry) {
    if geometry.line_words.is_empty() {
        return;
    }
    let mut cache = HashMap::new();
    let default = geometry
        .appearance
        .as_ref()
        .map_or([0.39, 0.37, 0.34], |s| s.edge_color);
    let base = geometry.technical_lines.len();
    for edge in &geometry.line_segments {
        let slot = edge.custom_dash[1];
        if edge.soft || edge.outside || slot == 0 {
            continue;
        }
        let Some(def) = geometry.line_words.get(&slot) else {
            continue;
        };
        let Some(label) = cache.entry(slot).or_insert_with(|| stamp(def)) else {
            continue;
        };
        let [a, b] = edge.points.map(Vec3::from_array);
        let length = a.distance(b);
        if length <= 1e-9 || length > label.period * 400. {
            continue;
        }
        let axis = (b - a) / length;
        // Dash phase starts at the original endpoint. Reverse only the glyph
        // basis on west- or south-going lines to keep the word in its own gap.
        let u = if axis.x < -1e-6 || (axis.x.abs() < 1e-6 && axis.y < 0.) {
            -axis
        } else {
            axis
        };
        let side = Vec3::Z.cross(u);
        let v = if side.length() < 1e-6 {
            Vec3::Y
        } else {
            side.normalize()
        };
        let normal = u.cross(v).normalize();
        let [r, g, b] = edge
            .material_color
            .map_or(default, |c| c.map(|x| f32::from(x) / 255.));
        let object = edge
            .object
            .as_ref()
            .and_then(|id| geometry.ids.get(id))
            .copied()
            .unwrap_or(0.);
        let points = |i: usize| label.offset + i as f32 * label.period;
        let count = ((length - label.offset - label.half_width) / label.period).floor() as i32 + 1;
        if count <= 0
            || label.vertices * count as usize
                > MAX_VERTICES - (geometry.technical_lines.len() - base)
        {
            continue;
        }
        for i in 0..count as usize {
            let at = points(i);
            if at < label.half_width {
                continue;
            }
            let origin = a + axis * at;
            for ring in &label.contours {
                for (&p, &q) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    geometry.technical_lines.extend([p, q].map(|[x, y]| Vertex {
                        point: (origin + u * x + v * y).to_array(),
                        object,
                        color_and_shade: [r, g, b, 1.],
                        ..Default::default()
                    }));
                }
            }
            geometry.words.push(Word {
                center: origin,
                normal,
                end: geometry.technical_lines.len() as u32,
            });
        }
    }
    geometry.word_vertices = (geometry.technical_lines.len() - base) as u32;
}

pub(super) struct Word {
    center: Vec3,
    normal: Vec3,
    end: u32,
}

// Reject a whole word if its anchor is hidden. The normal depth test
// still clips individual strokes that cross a visible boundary.
pub(super) fn visible_ranges(
    geometry: &Geometry,
    uniform: &super::Uniform,
    display: super::DisplayOptions,
    ranges: &mut Vec<std::ops::Range<u32>>,
) {
    ranges.clear();
    if geometry.words.is_empty() || !super::edges::regular_edges(display) {
        return;
    }
    let eye = Vec3::from_slice(&uniform.eye_and_fog_start);
    let forward = Vec3::from_slice(&uniform.forward_and_fog_end);
    let opaque = display.draws_filled_faces() && display.alpha_rule() != super::SurfaceAlpha::Xray;
    let mut start = geometry.technical_lines.len() as u32 - geometry.word_vertices;
    for word in &geometry.words {
        let begin = start;
        start = word.end;
        let delta = word.center - eye;
        let ray = if uniform.edge_view[3] > 0.5 {
            super::Ray {
                eye_position: Some(eye),
                origin: eye,
                direction: delta.normalize_or_zero(),
                limit: delta.length(),
            }
        } else {
            let depth = delta.dot(forward);
            super::Ray {
                eye_position: None,
                origin: word.center - depth * forward,
                direction: forward,
                limit: depth,
            }
        };
        if ray.limit <= 0.
            || word.normal.dot(ray.direction).abs() < 0.0001
            || (opaque && !geometry.visible_along(ray, word.center))
        {
            continue;
        }
        if let Some(last) = ranges.last_mut()
            && last.end == begin
        {
            last.end = word.end;
        } else {
            ranges.push(begin..word.end);
        }
    }
}
