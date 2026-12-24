// SPDX-License-Identifier: GPL-3.0-or-later
//! Infer the dimension from the pull, then lay it out just as the stored
//! dimension will be drawn. The original attachment is never re-picked here.
use super::DimensionLine;
use crate::drawing_vector::{length, Hypot, V3};
use crate::model::{dimensions, geometry};
use formo_api::Axis;
use std::convert::Infallible;

#[derive(Clone, Copy, Debug, Default)]
pub enum DimensionPull {
    #[default]
    Free,
    /// World direction of the extension lines, not the measurement axis.
    Along(Axis),
    /// Shift preserves the last displayed type and offset direction.
    Hold {
        direction: [f32; 3],
        axis: Option<Axis>,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct DimensionPlacement {
    pub offset: [f64; 3],
    pub axis: Option<Axis>,
    pub line: [[f64; 3]; 2],
    pub length_m: f64,
}

impl DimensionPlacement {
    pub fn hold(self) -> DimensionPull {
        DimensionPull::Hold {
            direction: self.offset.map(|v| v as f32),
            axis: self.axis,
        }
    }
}

fn unit(axis: Axis) -> V3 {
    match axis {
        Axis::X => V3(1., 0., 0.),
        Axis::Y => V3(0., 1., 0.),
        Axis::Z => V3(0., 0., 1.),
    }
}

impl DimensionPull {
    /// All positions are in metres in the model's world frame. Inputs match
    /// the viewport and stored endpoint precision. Reject collapsed picks.
    pub fn placement(
        self,
        endpoints: [[f32; 3]; 2],
        cursor: [f32; 3],
    ) -> Option<DimensionPlacement> {
        let v = |[x, y, z]: [f32; 3]| V3(x, y, z);
        let [a, b] = endpoints.map(v);
        let ab = b.sub(a);
        let delta = v(cursor).sub(a);
        let h = Hypot::native();
        let norm = |p| length(p, h);
        let dot = |p: V3, q| p.dot(q, h);
        let span = norm(ab);
        if !span.is_finite() || span <= 1e-4 {
            return None;
        }
        let d = ab.div(span);
        let aligned = || (delta.sub(d.mul(dot(delta, d))), None);
        let extension = |u| {
            let Ok(frame) = crate::dimension_layout::frame(
                ab,
                u,
                &|p| Ok::<_, Infallible>(norm(p)),
                &|p, q| Ok(dot(p, q)),
            );
            frame
        };
        let axes = [Axis::X, Axis::Y, Axis::Z];
        let min = 15_f32.to_radians().sin();
        let (offset, axis) = match self {
            Self::Free => {
                // A square pull stays aligned even beyond the endpoints.
                // Outside the 20 degree cone only a single overshot span
                // selects a projected dimension. Corners stay aligned.
                let w = delta.sub(ab.mul(0.5));
                let along = dot(w, d);
                let perp = norm(w.sub(d.mul(along)));
                let mut candidate = None;
                if along.abs() > 20_f32.to_radians().tan() * perp {
                    for axis in axes {
                        let u = unit(axis);
                        if !(min..=15_f32.to_radians().cos()).contains(&dot(d, u).abs()) {
                            continue;
                        }
                        let Some(e) = extension(u) else { continue };
                        let t = dot(delta, e);
                        let range = dot(ab, e);
                        if (t - t.clamp(range.min(0.), range.max(0.))).abs() <= 1e-9 {
                            continue;
                        }
                        if candidate.is_some() {
                            candidate = None;
                            break;
                        }
                        candidate = Some((e.mul(t), Some(axis)));
                    }
                }
                candidate.unwrap_or_else(aligned)
            }
            Self::Along(pull) => {
                let dir = unit(pull);
                let axis = axes.into_iter().find(|&axis| {
                    let u = unit(axis);
                    dot(d, u).abs() >= min
                        && extension(u).is_some_and(|e| dot(e, dir).abs() > 0.999)
                });
                if axis.is_none() && norm(dir.sub(d.mul(dot(dir, d)))) < 0.25 {
                    aligned()
                } else {
                    (dir.mul(dot(dir, delta)), axis)
                }
            }
            Self::Hold { direction, axis } => {
                let dir = v(direction);
                if norm(dir) < 1e-9 {
                    return None;
                }
                let dir = dir.div(norm(dir));
                (dir.mul(dot(delta, dir)), axis)
            }
        };
        let offset = geometry::point([offset.0, offset.1, offset.2].map(f64::from)).ok()?;
        let anchors = endpoints.map(|p| p.map(f64::from));
        let (line, length_m) =
            DimensionLine::projected(anchors, offset, axis.map(|k| ["x", "y", "z"][k.index()]));
        dimensions::check_line(anchors[0], line, length_m).ok()?;
        Some(DimensionPlacement {
            offset,
            axis,
            line,
            length_m,
        })
    }
}
