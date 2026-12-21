// SPDX-License-Identifier: GPL-3.0-or-later
//! Visibility evidence at the last click. Display triangles never supply
//! model vertices, seam identities or split positions.
use super::{linear, Line, Point};
use sculta_core::math::Vec3;

type Position = [f32; 3];

fn world(p: Position) -> Point {
    p.map(f64::from)
}

// Clip the remaining interval of a finite segment to one half-space.
fn clip([start, end]: &mut [f64; 2], [p, q]: [f64; 2]) -> bool {
    if p < 0. {
        if q < 0. {
            return false;
        }
        *start = start.max(p / (p - q));
    } else if q < 0. {
        *end = end.min(p / (p - q));
    }
    *start < *end
}

/// The plane swept by rays from a straight stroke to the near clip plane.
/// Within it, each point is A + u (B - A) + v D, where D points toward
/// the eye from A (or is the common orthographic viewing direction).
pub struct StrokeSight {
    line: [Point; 2],
    normal: Vec3,
    u: Vec3,
    v: Vec3,
    back: Vec3,
    depth: f64,
    perspective: bool,
    tie: f64,
}

impl StrokeSight {
    /// World coordinates in metres. `back` points from target to camera.
    pub fn new(
        stroke: [Position; 2],
        eye: Position,
        back: Position,
        near: f32,
        perspective: bool,
    ) -> Option<Self> {
        let line = stroke.map(world);
        let [a, b] = line.map(Vec3::from_array);
        let eye = Vec3::from_array(world(eye));
        let back = Vec3::from_array(world(back));
        let depth = (eye - a).dot(back) - f64::from(near);
        let d = if perspective { eye - a } else { back };
        let normal = (b - a).cross(d);
        let n2 = normal.dot(normal);
        if !(n2 > 1e-24
            && n2.is_finite()
            && near > 0.
            && depth > 0.
            && (eye - b).dot(back) > f64::from(near))
        {
            return None;
        }
        // Match the ownership test at the clicked endpoints for other
        // objects. A neighboring face on this sheet can meet it exactly.
        let tie = if perspective {
            0.0001 / d.dot(d).min((eye - b).dot(eye - b)).sqrt()
        } else {
            0.0001
        };
        Some(Self {
            line,
            normal,
            u: d.cross(normal) / n2,
            v: normal.cross(b - a) / n2,
            back,
            depth,
            perspective,
            tie,
        })
    }

    /// Clip before checking the plane distance. A slight warp on another
    /// triangle must not be extrapolated to the opposite end of the line.
    pub fn interval(&self, triangle: [Position; 3]) -> Option<[f64; 2]> {
        let points = triangle.map(world);
        let [a, b, c] = points.map(Vec3::from_array);
        let n = (b - a).cross(c - a);
        let len2 = n.dot(n);
        if len2 <= 1e-24 {
            return None;
        }
        let axis = linear::dominant(n);
        let mut range = [0., 1.];
        for i in 0..3 {
            let e = [points[i], points[(i + 1) % 3]];
            let side = linear::side(e, points[(i + 2) % 3], axis).signum();
            if !clip(
                &mut range,
                self.line.map(|v| linear::side(e, v, axis) * side),
            ) {
                return None;
            }
        }
        let [p, q] = self.line.map(|p| (Vec3::from_array(p) - a).dot(n));
        range
            .iter()
            .all(|t| (p + (q - p) * t).abs() < 0.00005 * len2.sqrt())
            .then_some(range)
    }

    /// Intersect a triangle with the sight plane, then clip the resulting
    /// segment to the finite ray fan. Ignore a tangency, a triangle seen
    /// exactly edge-on, or contact confined to a single projected point.
    pub fn blocked(&self, triangle: [Position; 3], same_object: bool) -> bool {
        let a = Vec3::from_array(self.line[0]);
        let points = triangle.map(world);
        let h = points.map(|p| (Vec3::from_array(p) - a).dot(self.normal));
        if h.iter().all(|x| *x > 0.) || h.iter().all(|x| *x < 0.) || h == [0.; 3] {
            return false;
        }
        let mut ends = [[0.; 3]; 2];
        let mut count = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            if h[i] == 0. {
                ends[count] = points[i];
            } else if h[j] != 0. && h[i].is_sign_negative() != h[j].is_sign_negative() {
                let line = Line {
                    p: [points[i], points[j]],
                    finite: true,
                };
                let Ok(p) = line.at([h[i], h[j]]) else {
                    return true;
                };
                ends[count] = p;
            } else {
                continue;
            }
            count += 1;
        }
        if count != 2 {
            return false;
        }
        let delta = ends.map(|p| Vec3::from_array(p) - a);
        let u = delta.map(|p| p.dot(self.u));
        let v = delta.map(|p| p.dot(self.v));
        let width = v.map(|t| if self.perspective { 1. - t } else { 1. });
        let tie = if same_object { 0. } else { self.tie };
        let mut range = [0., 1.];
        if !clip(&mut range, u)
            || !clip(&mut range, [width[0] - u[0], width[1] - u[1]])
            || !clip(&mut range, v.map(|t| t + tie))
            || !clip(&mut range, delta.map(|p| self.depth - p.dot(self.back)))
        {
            return false;
        }
        let [start, end] =
            range.map(|t| (u[0] + t * (u[1] - u[0])) / (width[0] + t * (width[1] - width[0])));
        (end - start).abs() > 1e-10
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_geometry_between_the_near_plane_and_the_selected_chord_blocks() {
        let a = [0., 0., 0.];
        let b = [6., 0., 0.];
        let tri = |x, z| [[x, -0.05, z], [x + 0.005, 0.05, z], [x - 0.005, 0.05, z]];
        for pair in [[a, b], [b, a]] {
            for perspective in [false, true] {
                let sight =
                    StrokeSight::new(pair, [2., 0., 10.], [0., 0., 1.], 1., perspective).unwrap();
                for (x, z, blocked) in [
                    (2., 5., true),
                    (2., 0., true),
                    (2., -0.00004, true),
                    (2., -0.001, false),
                    (2., 9.5, false),
                    (2., 11., false),
                    (6., 5., !perspective),
                    (0., 5., !perspective),
                    (4., 5., true),
                    (1., 5., true),
                ] {
                    assert_eq!(
                        sight.blocked(tri(x, z), false),
                        blocked,
                        "{pair:?} {perspective} {x} {z}"
                    );
                }
                assert!(!sight.blocked(tri(3., -0.00004), true));
                assert!(sight.blocked([[2., 0., 2.], [3., 0., 2.], [3., 1., 2.]], true));
                // A neighboring face can end on the picked boundary. A fold
                // projecting in front of the sheet must still block the edit.
                assert!(!sight.blocked([[0., -1., 0.], [0., 1., 0.], [1., 0., -1.]], true));
                assert!(sight.blocked([[0., -1., 0.], [0., 1., 0.], [1., 0., 1.]], true));
            }
        }
    }

    #[test]
    fn clips_the_eye_fan_on_a_skewed_line_at_unequal_depths() {
        let a = [-2., 1., 3.];
        let b = [5., 4., -4.];
        let eye = [8., 9., 10.];
        let d = [0., 0., 1.];
        let at = |t: f32, k: f32| {
            let p: [f32; 3] = std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
            let [x, y, z] = std::array::from_fn(|i| p[i] + k * (eye[i] - p[i]));
            [
                [x - 0.0002, y - 0.0002, z],
                [x + 0.0002, y - 0.0002, z],
                [x, y + 0.0002, z],
            ]
        };
        for line in [[a, b], [b, a]] {
            let sight = StrokeSight::new(line, eye, d, 0.1, true).unwrap();
            assert!(sight.blocked(at(0.01, 0.1), false));
            assert!(sight.blocked(at(0.75, 0.94), false));
            assert!(!sight.blocked(at(0.75, 0.999), false));
            assert!(!sight.blocked(at(0.3, -0.001), false));
            assert!(!sight.blocked(at(1.01, 0.9), false));
            assert!(!sight.blocked(at(-0.01, 0.1), false));
        }
        assert!(StrokeSight::new([a, a], eye, d, 0.1, true).is_none());
        assert!(StrokeSight::new([a, eye], eye, d, 0.1, true).is_none());
        assert!(StrokeSight::new([a, [-2., 1., 0.]], eye, d, 0.1, false).is_none());
    }
}
