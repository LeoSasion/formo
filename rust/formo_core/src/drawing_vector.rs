// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Shared single-precision drawing arithmetic. Document coordinates stay in f64.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hypot {
    /// libstdc++ (`std::__hypot3`): scale by the largest component.
    LibStdCxx,
    /// MSVC's STL (`_Hypot3` in `special_math.cpp`, Qt on Windows): the
    /// largest component swapped to the front, the other two divided by it
    /// and added to 1 in that order.
    Msvc,
    /// Apple libc++ with Clang's float32 FMA contraction (arm64 Qt).
    LibCxx,
}

#[derive(Clone, Copy)]
pub struct V3(pub f32, pub f32, pub f32);

impl V3 {
    #[inline]
    pub(crate) fn add(self, o: V3) -> V3 {
        V3(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
    #[inline]
    pub(crate) fn sub(self, o: V3) -> V3 {
        V3(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
    #[inline]
    pub(crate) fn mul(self, s: f32) -> V3 {
        V3(self.0 * s, self.1 * s, self.2 * s)
    }
    #[inline]
    pub(crate) fn div(self, s: f32) -> V3 {
        V3(self.0 / s, self.1 / s, self.2 / s)
    }
    #[inline]
    pub fn dot(self, o: V3, h: Hypot) -> f32 {
        if h == Hypot::LibCxx {
            return self.2.mul_add(o.2, self.0.mul_add(o.0, self.1 * o.1));
        }
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    #[inline]
    #[cfg(feature = "python")]
    pub(crate) fn cross(self, o: V3, h: Hypot) -> V3 {
        if h == Hypot::LibCxx {
            return V3(
                self.1.mul_add(o.2, -(self.2 * o.1)),
                self.2.mul_add(o.0, -(self.0 * o.2)),
                self.0.mul_add(o.1, -(self.1 * o.0)),
            );
        }
        V3(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
}

#[inline]
pub fn length(v: V3, h: Hypot) -> f32 {
    hypot3([v.0, v.1, v.2], h)
}

/// `std::hypot(x, y, z)` in float as the C++ library `h` computes it.
#[inline]
pub fn hypot3(v: [f32; 3], h: Hypot) -> f32 {
    match h {
        Hypot::LibCxx => {
            // Older libc++ <cmath> uses sqrt(x*x + y*y + z*z), all in f32,
            // without scaling (including its overflow/underflow behaviour).
            // Apple Clang contracts it as y*y, fma(x,x,y*y), fma(z,z,previous).
            // Explicit mul_add preserves those round-once operations in Rust.
            // Newer libc++ headers scale extreme inputs; this variant matches
            // the arm64 PySide6 6.11 wheel, not every libc++ build. The Qt probe
            // remains the gate for builds with different arithmetic.
            let [x, y, z] = v;
            z.mul_add(z, x.mul_add(x, y * y)).sqrt()
        }
        Hypot::LibStdCxx => {
            let (x, y, z) = (v[0].abs(), v[1].abs(), v[2].abs());
            let a = if x < y {
                if y < z {
                    z
                } else {
                    y
                }
            } else if x < z {
                z
            } else {
                x
            };
            if a != 0.0 {
                let (xa, ya, za) = (x / a, y / a, z / a);
                a * (xa * xa + ya * ya + za * za).sqrt()
            } else {
                0.0
            }
        }
        Hypot::Msvc => {
            let (mut x, mut y, mut z) = (v[0].abs(), v[1].abs(), v[2].abs());
            if x == f32::INFINITY || y == f32::INFINITY || z == f32::INFINITY {
                return f32::INFINITY;
            }
            if y > x {
                std::mem::swap(&mut x, &mut y);
            }
            if z > x {
                std::mem::swap(&mut x, &mut z);
            }
            // boost::math::tools::epsilon<float>() is FLT_EPSILON.
            if x * f32::EPSILON >= y && x * f32::EPSILON >= z {
                return x;
            }
            let (a, b) = (y / x, z / x);
            x * (1.0 + a * a + b * b).sqrt()
        }
    }
}

impl Hypot {
    pub(crate) const fn native() -> Self {
        if cfg!(windows) {
            Self::Msvc
        } else if cfg!(all(target_vendor = "apple", target_arch = "aarch64")) {
            Self::LibCxx
        } else {
            Self::LibStdCxx
        }
    }
}

pub(crate) fn newell_terms(
    points: impl Iterator<Item = V3> + Clone,
) -> impl Iterator<Item = [f64; 3]> {
    points
        .clone()
        .zip(points.clone().skip(1).chain(points.take(1)))
        .map(|(a, b)| {
            let (x0, y0, z0) = (a.0 as f64, a.1 as f64, a.2 as f64);
            let (x1, y1, z1) = (b.0 as f64, b.1 as f64, b.2 as f64);
            [
                (y0 - y1) * (z0 + z1),
                (z0 - z1) * (x0 + x1),
                (x0 - x1) * (y0 + y1),
            ]
        })
}

pub(crate) fn newell(points: impl Iterator<Item = V3> + Clone) -> V3 {
    // Face._newell: doubles over the float32 positions.
    let (mut nx, mut ny, mut nz) = (0.0f64, 0.0f64, 0.0f64);
    for [x, y, z] in newell_terms(points) {
        nx += x;
        ny += y;
        nz += z;
    }
    V3(nx as f32, ny as f32, nz as f32)
}

pub(crate) fn reverse_new_face(
    points: impl ExactSizeIterator<Item = V3> + Clone,
    eye: Option<V3>,
    arithmetic: Hypot,
) -> bool {
    if points.len() < 3 {
        return false;
    }
    let area = newell(points.clone());
    let magnitude = length(area, arithmetic);
    if f64::from(magnitude) < 1e-12 {
        return false;
    }
    if area.2.abs() > 0.5 * magnitude {
        return area.2 <= 0.;
    }
    eye.is_some_and(|view| {
        let count = points.len() as f32;
        let center = points.fold(V3(0., 0., 0.), V3::add).div(count);
        let front = area.dot(view.sub(center), arithmetic) > 0.;
        !front
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_plane_faces_up_even_when_looking_from_below() {
        let reversed = [V3(0., 0., 0.), V3(0., 1., 0.), V3(1., 1., 0.)];
        let eye = Some(V3(1., 1., -2.));
        assert!(reverse_new_face(reversed.into_iter(), eye, Hypot::Msvc));
        assert!(!reverse_new_face(
            reversed.into_iter().rev(),
            eye,
            Hypot::Msvc
        ));
        assert!(!reverse_new_face(
            reversed.into_iter().take(2),
            eye,
            Hypot::Msvc
        ));
    }

    #[test]
    fn vertical_without_view_keeps_input_order() {
        let loop_ = [V3(0., 0., 0.), V3(1., 0., 0.), V3(1., 0., 1.)];
        assert!(!reverse_new_face(loop_.into_iter(), None, Hypot::Msvc));
        for y in [-1., 0., 1.] {
            let eye = Some(V3(0., y, 0.));
            assert_eq!(
                reverse_new_face(loop_.into_iter(), eye, Hypot::Msvc),
                y >= 0.
            );
        }
    }
}
