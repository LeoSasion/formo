// SPDX-License-Identifier: GPL-3.0-or-later
//! Exact axis-aligned placements. Store upright headings compactly. A tilted
//! frame holds the complete signed matrix, including any reflection.
use super::{point, translate, Point, Result};
use formo_api::{Axis, Frame, Object};
use meshbrep::primitives::Transform;
use sculta_core::math::Vec3;

pub(in crate::model) fn orient([x, y, z]: Point, degrees: u16) -> Point {
    match degrees {
        90 => [-y, x, z],
        180 => [-x, -y, z],
        270 => [y, -x, z],
        _ => [x, y, z],
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::model) struct Orientation {
    pub degrees: u16,
    pub mirrored: bool,
    pub frame: Option<Frame>,
}

impl From<&Object> for Orientation {
    fn from(item: &Object) -> Self {
        Self {
            degrees: item.rotation_z,
            mirrored: item.mirrored,
            frame: item.frame,
        }
    }
}

impl Orientation {
    pub fn write(self, item: &mut Object) {
        item.rotation_z = self.degrees;
        item.mirrored = self.mirrored;
        item.frame = self.frame;
    }

    pub fn apply(self, [x, y, z]: Point) -> Point {
        if let Some(rows) = self.frame {
            rows.map(|[a, b, c]| f64::from(a) * x + f64::from(b) * y + f64::from(c) * z)
        } else {
            orient([x, if self.mirrored { -y } else { y }, z], self.degrees)
        }
    }

    pub fn rows(self) -> Frame {
        self.frame.unwrap_or_else(|| {
            let [c, s, _] = orient([1., 0., 0.], self.degrees).map(|v| v as i8);
            let sign = if self.mirrored { -1 } else { 1 };
            [[c, -s * sign, 0], [s, c * sign, 0], [0, 0, 1]]
        })
    }

    /// Factor out reflection in local Y. The remaining proper rotation is
    /// safe for analytic tags and surfaces whose winding was already fixed.
    pub fn proper(self) -> [Point; 3] {
        self.rows()
            .map(|[a, b, c]| [a, if self.mirrored { -b } else { b }, c].map(f64::from))
    }

    fn from_rows(rows: Frame) -> Self {
        let [x, y, z] = rows.map(|r| Vec3::from_array(r.map(f64::from)));
        let mirrored = x.cross(y).dot(z) < 0.;
        if rows[2] != [0, 0, 1] {
            return Self {
                degrees: 0,
                mirrored,
                frame: Some(rows),
            };
        }
        let degrees = match [rows[0][0], rows[1][0]] {
            [0, 1] => 90,
            [-1, 0] => 180,
            [0, -1] => 270,
            _ => 0,
        };
        Self {
            degrees,
            mirrored,
            frame: None,
        }
    }

    pub fn read(m: &[f64; 16]) -> Option<Self> {
        if [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] {
            return None;
        }
        let mut rows = [[0_i8; 3]; 3];
        let mut used = [false; 3];
        for (r, row) in rows.iter_mut().enumerate() {
            let mut found = false;
            for (c, x) in row.iter_mut().enumerate() {
                let v = m[c * 4 + r];
                if v == 0. {
                    continue;
                }
                if v.abs() != 1. || found || used[c] {
                    return None;
                }
                *x = v as i8;
                used[c] = true;
                found = true;
            }
            if !found {
                return None;
            }
        }
        Some(Self::from_rows(rows))
    }

    pub fn reflected(self, axis: Axis) -> Self {
        let mut rows = self.rows();
        let i = axis.index();
        rows[i] = rows[i].map(|v| -v);
        Self::from_rows(rows)
    }

    pub fn turn(axis: Axis, degrees: u16) -> Self {
        if matches!(axis, Axis::Z) {
            return Self {
                degrees,
                ..Self::default()
            };
        }
        let mut angles = [0.; 3];
        angles[axis.index()] = f64::from(degrees);
        // meshbrep special-cases quadrant angles, with no sine residual.
        Self::from_rows(
            Transform::rotate(angles)
                .0
                .map(|[a, b, c, _]| [a as i8, b as i8, c as i8]),
        )
    }

    /// Compose world-space edits. Both inputs are exact signed permutations.
    pub fn after(self, previous: Self) -> Self {
        if self.frame.is_none() && !self.mirrored && previous.frame.is_none() {
            return Self {
                degrees: (self.degrees + previous.degrees) % 360,
                ..previous
            };
        }
        let a = self.rows();
        let b = previous.rows();
        Self::from_rows(a.map(|row| {
            std::array::from_fn(|j| row[0] * b[0][j] + row[1] * b[1][j] + row[2] * b[2][j])
        }))
    }

    pub fn relative_to(self, from: Self) -> Self {
        let m = from.rows();
        let inverse = Self::from_rows(std::array::from_fn(|i| m.map(|row| row[i])));
        self.after(inverse)
    }

    pub fn pivoted(self, old: Point, pivot: Point) -> Result<Point> {
        let center = point(pivot)?;
        let rel = std::array::from_fn(|i| old[i] - center[i]);
        let new = self.apply(rel);
        translate(old, std::array::from_fn(|i| new[i] - rel[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn matrix(o: Orientation) -> [f64; 16] {
        let mut m = [0.; 16];
        m[15] = 1.;
        for (r, row) in o.rows().into_iter().enumerate() {
            for (c, x) in row.into_iter().enumerate() {
                m[c * 4 + r] = x.into();
            }
        }
        m
    }

    #[test]
    fn frame_group_covers_48_exact_poses_and_all_projection_deltas() {
        let mut seen = HashSet::new();
        let mut frames = vec![];
        for (axis, degrees) in [
            (Axis::X, 0),
            (Axis::X, 90),
            (Axis::X, 180),
            (Axis::X, 270),
            (Axis::Y, 90),
            (Axis::Y, 270),
        ] {
            let tilt = Orientation::turn(axis, degrees);
            for heading in [0, 90, 180, 270] {
                let a = tilt.after(Orientation::turn(Axis::Z, heading));
                for frame in [a, a.reflected(Axis::X)] {
                    assert!(seen.insert(frame.rows()));
                    assert_eq!(Orientation::read(&matrix(frame)), Some(frame));
                    let [x, y, z] = frame.proper().map(Vec3::from_array);
                    assert_eq!(x.cross(y), z);
                    frames.push(frame);
                }
            }
        }
        assert_eq!(frames.len(), 48);
        assert_eq!(frames.iter().filter(|f| f.frame.is_none()).count(), 8);
        let p = [739.0, -127.25, 0.003125];
        for &a in &frames {
            for &b in &frames {
                let delta = b.relative_to(a);
                assert_eq!(delta.after(a), b);
                assert_eq!(delta.apply(a.apply(p)), b.apply(p));
                assert_eq!(a.after(b).apply(p), a.apply(b.apply(p)));
            }
        }
    }

    #[test]
    fn frame_group_rejects_non_rigid_or_inexact_transforms() {
        let m = matrix(Orientation::turn(Axis::X, 90));
        for i in 0..12 {
            for change in [f64::NAN, 1e-12, 1., -1., 2.] {
                let mut bad = m;
                bad[i] += change;
                // Flipping a sign is a valid, differently handed transform.
                if bad[i] == -m[i] {
                    continue;
                }
                assert_eq!(Orientation::read(&bad), None);
            }
        }
        let mut bad = m;
        bad[15] = 0.999999999999;
        assert_eq!(Orientation::read(&bad), None);
    }
}
