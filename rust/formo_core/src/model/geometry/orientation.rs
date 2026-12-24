// SPDX-License-Identifier: GPL-3.0-or-later
//! Rigid placements. Exact upright quarter turns have a compact encoding.
//! Every other frame includes the complete rotation and any reflection.
use super::{point, precise_point, Point, Result};
use formo_api::{Axis, Frame, Object, RotationAxis};
use meshbrep::primitives::Transform;
use sculta_core::math::Vec3;

fn orient([x, y, z]: Point, degrees: u16) -> Point {
    match degrees {
        90 => [-y, x, z],
        180 => [-x, -y, z],
        270 => [y, -x, z],
        _ => [x, y, z],
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(in crate::model) struct Orientation {
    pub degrees: u16,
    pub mirrored: bool,
    pub frame: Option<Frame>,
    // Positive finite IEEE values, kept separate from the rigid frame.
    pub stretch: Option<[u64; 3]>,
}

impl From<&Object> for Orientation {
    fn from(item: &Object) -> Self {
        Self {
            degrees: item.rotation_z,
            mirrored: item.mirrored,
            frame: item.frame,
            stretch: item.instance_scale.as_deref().map(|v| v.map(f64::to_bits)),
        }
    }
}

fn rigid([x, y, z]: [Vec3; 3], tolerance: f64) -> bool {
    [
        x.dot(x) - 1.,
        y.dot(y) - 1.,
        z.dot(z) - 1.,
        x.dot(y),
        x.dot(z),
        y.dot(z),
    ]
    .into_iter()
    .all(|v| v.abs() <= tolerance)
}

/// A rigid frame with only one nonzero component along an axis has
/// magnitude one there. Enforce this after a floating-point composition
/// (even a cross product can drift). Never erase a small nonzero entry.
/// On import we only compare against this form, without repairing input.
fn unit_axes(mut frame: Frame) -> Frame {
    for _ in 0..2 {
        for row in &mut frame.0 {
            let mut values = row.iter_mut().filter(|x| **x != 0.);
            if let (Some(v), None) = (values.next(), values.next()) {
                *v = v.signum();
            }
        }
        frame = frame.transposed();
    }
    frame
}

impl Orientation {
    pub(in crate::model) fn proper_frame(frame: Frame) -> bool {
        unit_axes(frame) == frame
            && rigid(frame.0.map(Vec3::from_array), 128. * f64::EPSILON)
            && !Self::from_rows(frame).mirrored
    }

    pub fn write(self, item: &mut Object) {
        item.rotation_z = self.degrees;
        item.mirrored = self.mirrored;
        item.frame = self.frame;
    }

    pub fn linear(self) -> Frame {
        let mut frame = self.rows();
        if let Some(scale) = self.stretch {
            let scale = scale.map(f64::from_bits);
            for row in &mut frame.0 {
                *row = std::array::from_fn(|i| row[i] * scale[i]);
            }
        }
        frame
    }

    pub fn apply(self, [x, y, z]: Point) -> Point {
        if self.stretch.is_some() {
            return self.linear().apply([x, y, z]);
        }
        if let Some(frame) = self.frame {
            frame.apply([x, y, z])
        } else {
            orient([x, if self.mirrored { -y } else { y }, z], self.degrees)
        }
    }

    pub fn rows(self) -> Frame {
        self.frame.unwrap_or_else(|| {
            let [c, s, _] = orient([1., 0., 0.], self.degrees);
            let sign = if self.mirrored { -1. } else { 1. };
            Frame([[c, -s * sign, 0.], [s, c * sign, 0.], [0., 0., 1.]])
        })
    }

    pub fn aligned(self) -> bool {
        self.frame.is_none_or(|frame| frame.signed().is_some())
    }

    /// Factor out reflection in local Y. The remaining proper rotation is
    /// safe for analytic tags and surfaces whose winding was already fixed.
    pub fn proper(self) -> [Point; 3] {
        self.rows()
            .0
            // A reflected f64 zero can change an analytic seam through
            // atan2. Match the original integer axes, including the sign of zero.
            .map(|[a, b, c]| {
                [a, if self.mirrored { -b } else { b }, c].map(|v| if v == 0. { 0. } else { v })
            })
    }

    pub(in crate::model) fn from_rows(rows: Frame) -> Self {
        let [x, y, z] = rows.0.map(Vec3::from_array);
        let mirrored = x.cross(y).dot(z) < 0.;
        if let Some([a, b, [0, 0, 1]]) = rows.signed() {
            let degrees = match [a[0], b[0]] {
                [0, 1] => 90,
                [-1, 0] => 180,
                [0, -1] => 270,
                _ => 0,
            };
            return Self {
                degrees,
                mirrored,
                frame: None,
                stretch: None,
            };
        }
        Self {
            degrees: 0,
            mirrored,
            frame: Some(rows),
            stretch: None,
        }
    }

    /// Read only orthonormal frames, including mirrors. Preserve the original
    /// components exactly on load. Never repair shear or scale during import.
    pub fn read(m: &[f64; 16]) -> Option<Self> {
        if [m[3], m[7], m[11], m[15]] != [0., 0., 0., 1.] {
            return None;
        }
        let rows = Frame(std::array::from_fn(|r| {
            std::array::from_fn(|c| m[4 * c + r])
        }));
        (unit_axes(rows) == rows && rigid(rows.0.map(Vec3::from_array), 128. * f64::EPSILON))
            .then(|| Self::from_rows(rows))
    }

    /// Use the drawing convention for the default in-plane axis. A user
    /// supplied axis must have an unambiguous projection. Never silently
    /// replace a degenerate direction with the library's fallback.
    pub fn on_plane(plane: formo_api::WorkPlane) -> Result<Self> {
        let invalid = || {
            formo_api::Failure::new(
                "plane",
                "Use a nonzero normal and an independent X direction.",
            )
        };
        let n = super::direction(plane.normal).ok_or_else(invalid)?;
        let hint = if let Some(value) = plane.x_hint {
            let hint = super::direction(value).ok_or_else(invalid)?;
            if n.cross(hint).len_sq() <= 1e-12 {
                return Err(invalid());
            }
            hint
        } else if n.cross(Vec3::X).len_sq() >= 0.01 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let u = sculta_core::analytic::ortho_ref_dir(n, Some(hint));
        let v = n.cross(u).normalized();
        let u = v.cross(n).normalized();
        let rows = unit_axes(Frame([u, v, n].map(|a| a.to_array())).transposed());
        if !rigid(rows.0.map(Vec3::from_array), 128. * f64::EPSILON) {
            return Err(invalid());
        }
        Ok(Self::from_rows(rows))
    }

    pub fn reflected(self, axis: Axis) -> Self {
        let mut rows = self.rows();
        let i = axis.index();
        rows.0[i] = rows.0[i].map(|v| -v);
        Self::from_rows(rows)
    }

    /// Rotate in an orthonormal basis whose normal is the directed
    /// world axis. Only the two small matrices change coordinate space.
    /// The mesh and pivot never leave the document's coordinate system.
    pub fn about(axis: RotationAxis, degrees: f64) -> Result<Self> {
        if let Some((axis, sign)) = axis.cardinal() {
            return Ok(Self::turn(axis, sign * degrees));
        }
        let RotationAxis::Direction(vector) = axis else {
            unreachable!()
        };
        let normal = super::direction(vector).ok_or_else(|| {
            formo_api::Failure::new("rotation", "Use a finite nonzero rotation axis.")
        })?;
        let turn = Self::turn(Axis::Z, degrees);
        if turn == Self::default() {
            return Ok(turn);
        }
        let u = sculta_core::analytic::ortho_ref_dir(normal, None);
        let v = normal.cross(u);
        let plane = Frame([u, v, normal].map(|v| v.to_array()));
        Ok(Self::from_rows(plane.transposed())
            .after(turn)
            .after(Self::from_rows(plane)))
    }

    pub fn turn(axis: Axis, degrees: impl Into<f64>) -> Self {
        // Keep the exact quadrant and the small signed remainder separate.
        // In particular a nearby fractional angle must not round to 90°.
        let angle = degrees.into() % 360.;
        let quadrant = (angle / 90.).round();
        let rest = angle - quadrant * 90.;
        let matrix = |angle| {
            let mut angles = [0.; 3];
            angles[axis.index()] = angle;
            Frame(Transform::rotate(angles).0.map(|[a, b, c, _]| [a, b, c]))
        };
        let basis = Self::from_rows(matrix(quadrant * 90.));
        if rest == 0. {
            return basis;
        }
        let residual = matrix(rest.abs());
        let rotation = if rest > 0. {
            residual
        } else {
            residual.transposed()
        };
        basis.after(Self::from_rows(rotation))
    }

    /// Compose in world order. Bound roundoff during long edit sequences,
    /// without changing a stored frame on import or perturbing exact axes.
    pub fn after(self, previous: Self) -> Self {
        if self == Self::default() {
            return previous;
        }
        if previous == Self::default() {
            return self;
        }
        if self.frame.is_none() && !self.mirrored && previous.frame.is_none() {
            return Self {
                degrees: (self.degrees + previous.degrees) % 360,
                ..previous
            };
        }
        let a = self.rows().0;
        let b = previous.rows().0;
        let mut result = Frame(a.map(|row| {
            std::array::from_fn(|j| row[0] * b[0][j] + row[1] * b[1][j] + row[2] * b[2][j])
        }));
        let rows = result.0.map(Vec3::from_array);
        if !rigid(rows, 32. * f64::EPSILON) {
            let [x, y, _] = rows;
            let x = x.normalized();
            let y = (y - x * x.dot(y)).normalized();
            let z = if self.mirrored == previous.mirrored {
                x.cross(y)
            } else {
                y.cross(x)
            };
            result = Frame([x, y, z].map(|v| v.to_array()));
        }
        Self { stretch: previous.stretch, ..Self::from_rows(unit_axes(result)) }
    }

    pub fn relative_to(self, from: Self) -> Self {
        self.after(Self::from_rows(from.rows().transposed()))
    }

    /// In a composed transform, a zero entry can retain a residual
    /// even when the child offset has only one nonzero coordinate.
    /// Use the formation bound solely for the lost-movement diagnostic.
    /// Keep both the real displacement and the original direction.
    pub fn offset_roundoff(self, point: Point) -> f64 {
        if self.aligned() {
            return 0.;
        }
        16. * f64::EPSILON * point.into_iter().map(f64::abs).fold(0., f64::max)
    }

    pub fn pivoted(self, old: Point, pivot: Point) -> Result<(Point, Point)> {
        // Validate range without rounding the pivot. A turn about a diagonal
        // may itself be an exact permutation, but its pivot need not be.
        point(pivot)?;
        let relative = std::array::from_fn(|i| old[i] - pivot[i]);
        let shifted = self.apply(relative);
        let destination = std::array::from_fn(|i| {
            if shifted[i] == relative[i] {
                old[i]
            } else {
                pivot[i] + shifted[i]
            }
        });
        let stored = precise_point(
            destination,
            "Move the pivot closer to the model origin to preserve rotation precision.",
        )?;
        if self.aligned() && (0..3).any(|i| shifted[i] != relative[i] && old[i] == stored[i]) {
            return super::fail("precision", "The turn would lose a change of position.");
        }
        Ok((stored, destination))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn matrix(o: Orientation) -> [f64; 16] {
        let mut m = [0.; 16];
        m[15] = 1.;
        for (r, row) in o.rows().0.into_iter().enumerate() {
            for (c, x) in row.into_iter().enumerate() {
                m[c * 4 + r] = x;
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
    fn a_long_series_of_composed_turns_is_always_readable_including_cancellation() {
        for (index, angle) in [0.75, 30., 37.125, 89.999999, 90.000001, -116.4]
            .into_iter()
            .enumerate()
        {
            for mirrored in [false, true] {
                let initial = if mirrored {
                    Orientation::default().reflected(Axis::X)
                } else {
                    Orientation::default()
                };
                let mut frame = initial;
                let step = |i: usize| {
                    if index % 2 == 0 {
                        Axis::Z
                    } else {
                        [Axis::X, Axis::Y, Axis::Z][i % 3]
                    }
                };
                for (i, degrees) in (0..500)
                    .map(|i| (i, angle))
                    .chain((0..500).rev().map(|i| (i, -angle)))
                {
                    frame = Orientation::turn(step(i), degrees).after(frame);
                    assert_eq!(frame.mirrored, mirrored);
                    assert_eq!(
                        Orientation::read(&matrix(frame)),
                        Some(frame),
                        "step {i} angle {degrees}"
                    );
                }
                for (a, b) in matrix(frame).into_iter().zip(matrix(initial)) {
                    assert!((a - b).abs() < 1e-12);
                }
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
