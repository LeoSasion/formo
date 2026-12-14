// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! What `views.viewport._face_geometry` computes per face — the Newell
//! normal, the area, the centroid and the triangles — from arrays instead
//! of `Face` objects (the experimental engine's lazy meshes).
//!
//! QVector3D is float32, and the Python code goes through it: every
//! vector operation here is the float32 operation Qt performs, in Qt's
//! order (`f32`), and every Python float operation is an `f64` one.
//! `length()` is `std::hypot(x, y, z)`, which differs between C++ standard
//! libraries; `Hypot` names the formula, and `core._native` checks at
//! start-up that it is the one this Qt uses (none: the Python bake).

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

// Qt returns a float dot product. Bound the error even if its compiler fuses
// products and sums; at the predicate boundary the caller uses Qt itself.
pub(crate) fn dot_with_error(a: (f32, f32, f32), b: (f32, f32, f32)) -> (f64, f64) {
    let x = f64::from(a.0) * f64::from(b.0);
    let y = f64::from(a.1) * f64::from(b.1);
    let z = f64::from(a.2) * f64::from(b.2);
    let magnitude = x.abs() + y.abs() + z.abs();
    let error = if magnitude.is_finite() && magnitude < f64::from(f32::MAX) {
        magnitude * 1e-6 + 1e-37
    } else {
        f64::INFINITY
    };
    (x + y + z, error)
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
                if y < z { z } else { y }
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

#[inline]
fn fuzzy_null(f: f32) -> bool {
    f.abs() <= 0.00001f32
}

/// `QVector3D::normalized()`.
#[inline]
pub fn normalized(v: V3, h: Hypot) -> V3 {
    normalized_with_length(v, length(v, h))
}

#[inline]
pub(crate) fn normalized_with_length(v: V3, len: f32) -> V3 {
    if fuzzy_null(len - 1.0) {
        v
    } else if fuzzy_null(len) {
        V3(0.0, 0.0, 0.0)
    } else {
        V3(v.0 / len, v.1 / len, v.2 / len)
    }
}

/// The editing plane for a polygon with four or more corners. Pick
/// the farthest direction, then the widest triangle, with the first
/// occurrence winning both ties. Unlike a display outline, a collapsed
/// polygon must fail, and even the direction is computed in f64.
pub(crate) fn fold_planar(points: &[[f32; 3]], tolerance: f64, line_gap: f64) -> bool {
    let Some(&first) = points.first() else { return false; };
    let a = first.map(f64::from);
    if !a.iter().all(|x| x.is_finite()) {
        return false;
    }
    let relative = |p: &[f32; 3]| -> [f64; 3] {
        std::array::from_fn(|j| f64::from(p[j]) - a[j])
    };
    let squared = |[x, y, z]: [f64; 3]| x * x + y * y + z * z;
    let mut farthest = 0.0;
    let mut u = [0.; 3];
    for p in &points[1..] {
        let d = relative(p);
        let size = squared(d);
        if size > farthest {
            farthest = size;
            u = d;
        }
    }
    let [ux, uy, uz] = u;
    let mut best = 0.;
    let mut normal = [0.; 3];
    for v in points {
        let [x, y, z] = relative(v);
        let cross = [uy * z - uz * y, uz * x - ux * z, ux * y - uy * x];
        let size = squared(cross);
        if size > best {
            best = size;
            normal = cross;
        }
    }
    let length = best.sqrt();
    if !(length > 1e-6 || length > line_gap * farthest.sqrt()) {
        return false;
    }
    let [nx, ny, nz] = normal.map(|v| v / length);
    points.iter().map(relative).all(|[x, y, z]|
        (nx * x + ny * y + nz * z).abs() <= tolerance)
}

/// Workbench outline eligibility, in outer-then-hole order. As in
/// arrangement.coplanar_plane, the first direction and first normal win,
/// even when Qt normalizes a short vector to zero. Degeneracies are planar.
pub(crate) fn outline_planar(points: &[V3], h: Option<Hypot>) -> Option<bool> {
    if points.len() < 3 {
        return Some(true);
    }
    let o = points[0];
    // A constant component proves planarity without knowing Qt's length
    // formula. Leave other cold, uncalibrated planes to the Qt predicate.
    if points.iter().all(|p| p.2 == o.2)
        || points.iter().all(|p| p.0 == o.0)
        || points.iter().all(|p| p.1 == o.1)
    {
        return Some(true);
    }
    let h = h?;
    let unit = |v| {
        let len = length(v, h);
        (f64::from(len) > 1e-6).then(|| normalized_with_length(v, len))
    };
    let deltas = || points[1..].iter().map(|p| p.sub(o));
    let Some(direction) = deltas().find_map(unit) else { return Some(true) };
    let Some(normal) = deltas().find_map(|v| unit(direction.cross(v, h))) else {
        return Some(true);
    };
    Some(!deltas().any(|v| f64::from(normal.dot(v, h).abs()) > 1e-4))
}

/// `core.triangulate.plane_axes`.
pub fn plane_axes(normal: V3, h: Hypot) -> (V3, V3) {
    let n = normalized(normal, h);
    let mut r = V3(1.0, 0.0, 0.0);
    let mut u = r.sub(n.mul(r.dot(n, h)));
    if (length(u, h) as f64) < 0.1 {
        r = V3(0.0, 1.0, 0.0);
        u = r.sub(n.mul(r.dot(n, h)));
    }
    let u = normalized(u, h);
    let v = normalized(n.cross(u, h), h);
    (u, v)
}

/// CPython's `sum()` of floats (3.12+): Neumaier's compensated sum, the
/// compensation added at the end when it is finite and not zero.
pub fn py_sum<I: Iterator<Item = f64>>(xs: I, compensated: bool) -> f64 {
    let mut f = 0.0f64;
    let mut c = 0.0f64;
    for x in xs {
        if !compensated {
            f += x;                 // CPython before 3.12
            continue;
        }
        let t = f + x;
        if f.abs() >= x.abs() {
            c += (f - t) + x;
        } else {
            c += (x - t) + f;
        }
        f = t;
    }
    if c != 0.0 && c.is_finite() {
        f += c;
    }
    f
}

/// `core.triangulate.is_convex`.
fn is_convex(poly: &[(f64, f64)]) -> bool {
    let n = poly.len();
    if n < 4 {
        return true;
    }
    let mut s = 0i8;
    for i in 0..n {
        let (o, a, b) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
        let cr = (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
        if cr > 1e-9 {
            if s < 0 {
                return false;
            }
            s = 1;
        } else if cr < -1e-9 {
            if s > 0 {
                return false;
            }
            s = -1;
        }
    }
    true
}

/// One face's geometry. `rings`: its rings as vertex indices, outer first.
pub struct FaceGeom {
    pub normal: V3,
    pub ln: f32,
    pub centroid: Option<V3>,
    /// Corner vertex indices, three per triangle.
    pub tris: Triangles,
    /// The viewport's `_normal_of` (Qt's `normalized()`, not a division)
    /// and `_tris_of` (triangulated with it): what textured and two-side
    /// faces are drawn with. `None`: the same triangles as `tris`.
    pub unit: V3,
    pub tris_unit: Option<Triangles>,
}

/// Workbench drawing uses the mesh exporter's 3D area, not the projected area.
pub(crate) fn triangle_area(corners: [[f32; 3]; 3]) -> f64 {
    // Promote before subtracting, just as the export filter does.
    let [a, b, c] = corners.map(|v| v.map(f64::from));
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let x = ab[1] * ac[2] - ab[2] * ac[1];
    let y = ab[2] * ac[0] - ab[0] * ac[2];
    let z = ab[0] * ac[1] - ab[1] * ac[0];
    0.5 * (x * x + y * y + z * z).sqrt()
}

pub(crate) fn retained_triangle(points: &[V3], tri: [u32; 3], minimum: f64) -> bool {
    let corners = tri.map(|i| {
        let V3(x, y, z) = points[i as usize];
        [x, y, z]
    });
    triangle_area(corners) >= minimum
}

pub(crate) enum Triangles {
    Empty,
    One([u32; 3]),
    Two([[u32; 3]; 2]),
    Many(Vec<[u32; 3]>),
}

impl Triangles {
    pub(crate) fn as_slice(&self) -> &[[u32; 3]] {
        match self {
            Self::Empty => &[],
            Self::One(tri) => std::slice::from_ref(tri),
            Self::Two(tris) => tris,
            Self::Many(tris) => tris,
        }
    }
}

pub(crate) fn triangles(pos: &[V3], rings: &[&[u32]], normal: V3, h: Hypot) -> Triangles {
    let outer = rings[0];
    if outer.len() < 3 {
        return Triangles::Empty;
    }
    if let ([a, b, c], []) = (outer, &rings[1..]) {
        return Triangles::One([*a, *b, *c]);
    }
    let (u, v) = plane_axes(normal, h);
    let origin = pos[outer[0] as usize];
    projected_triangles(rings, |i| {
        let rel = pos[i as usize].sub(origin);
        (rel.dot(u, h) as f64, rel.dot(v, h) as f64)
    })
}

pub(crate) fn projected_triangles(
    rings: &[&[u32]], proj: impl Fn(u32) -> (f64, f64),
) -> Triangles {
    let outer = rings[0];
    let m = outer.len();
    if m < 3 {
        return Triangles::Empty;
    }
    let holes = rings[1..].iter().copied().filter(|r| r.len() >= 3);
    let no_holes = holes.clone().next().is_none();
    let mut pts = if no_holes {
        match *outer {
            [a, b, c] => return Triangles::One([a, b, c]),
            [a, b, c, d] => {
                let projected = [proj(a), proj(b), proj(c), proj(d)];
                if is_convex(&projected) {
                    return Triangles::Two([[a, b, c], [a, c, d]]);
                }
                projected.to_vec()
            }
            _ => {
                let projected: Vec<_> = outer.iter().map(|&i| proj(i)).collect();
                if is_convex(&projected) {
                    return Triangles::Many(outer[1..].windows(2)
                        .map(|p| [outer[0], p[0], p[1]]).collect());
                }
                projected
            }
        }
    } else {
        outer.iter().map(|&i| proj(i)).collect()
    };
    let mut master: Vec<u32> = outer.to_vec();
    let mut hole_idx = Vec::new();
    for hr in holes {
        hole_idx.push(master.len());
        master.extend_from_slice(hr);
        pts.extend(hr.iter().map(|&i| proj(i)));
    }
    Triangles::Many(crate::earcut::earcut(&pts, &hole_idx).into_iter()
        .map(|t| [master[t[0]], master[t[1]], master[t[2]]]).collect())
}

fn newell_terms(points: impl Iterator<Item = V3> + Clone) -> impl Iterator<Item = [f64; 3]> {
    points.clone().zip(points.clone().skip(1).chain(points.take(1))).map(|(a, b)| {
        let (x0, y0, z0) = (a.0 as f64, a.1 as f64, a.2 as f64);
        let (x1, y1, z1) = (b.0 as f64, b.1 as f64, b.2 as f64);
        [(y0 - y1) * (z0 + z1), (z0 - z1) * (x0 + x1), (x0 - x1) * (y0 + y1)]
    })
}

/// core.triangulate._newell adds one rounded Qt vector per edge. Its
/// winding decision must keep that order even far from the origin.
pub(crate) fn region_area(points: &[[f32; 3]]) -> [f32; 3] {
    let mut n = [0_f32; 3];
    for term in newell_terms(points.iter().map(|&[x, y, z]| V3(x, y, z))) {
        for i in 0..3 {
            n[i] += term[i] as f32;
        }
    }
    n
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

fn loop_centroid(points: impl ExactSizeIterator<Item = V3> + Clone, compensated: bool) -> V3 {
    // Face.centroid: Python's sum() over the loop (compensated, as
    // CPython 3.12+ adds floats), / count.
    let cnt = points.len() as f64;
    if cnt == 0.0 {
        return V3(0.0, 0.0, 0.0);
    }
    let cx = py_sum(points.clone().map(|p| p.0 as f64), compensated);
    let cy = py_sum(points.clone().map(|p| p.1 as f64), compensated);
    let cz = py_sum(points.map(|p| p.2 as f64), compensated);
    V3((cx / cnt) as f32, (cy / cnt) as f32, (cz / cnt) as f32)
}

pub(crate) fn mesh_normal(outer: &[V3], h: Hypot) -> V3 {
    loop_normal(outer.iter().copied(), h)
}

pub(crate) fn loop_normal(outer: impl ExactSizeIterator<Item = V3> + Clone, h: Hypot) -> V3 {
    if outer.len() >= 3 {
        let raw = newell(outer);
        mesh_normal_from_newell(raw, length(raw, h))
    } else {
        V3(0.0, 0.0, 1.0)
    }
}

pub(crate) fn mesh_normal_from_newell(raw: V3, len: f32) -> V3 {
    if (len as f64) < 1e-9 { V3(0.0, 0.0, 1.0) } else { raw.div(len) }
}

pub(crate) fn probe_frame(outer: &[V3], h: Hypot, compensated: bool) -> (V3, V3, V3, V3) {
    let normal = mesh_normal(outer, h);
    let center = loop_centroid(outer.iter().copied(), compensated);
    // core.orient._on_face calls arrangement.plane_basis on a normalized normal.
    let n = normalized(normalized(normal, h), h);
    let mut reference = V3(1.0, 0.0, 0.0);
    if (reference.dot(n, h).abs() as f64) > 0.9 {
        reference = V3(0.0, 1.0, 0.0);
    }
    let u = normalized(reference.sub(n.mul(reference.dot(n, h))), h);
    let v = normalized(n.cross(u, h), h);
    (normal, center, u, v)
}

/// The existing even-odd test at (0, 0) in the face's projection frame.
pub(crate) fn probe_center_inside(outer: &[V3], center: V3, u: V3, v: V3) -> bool {
    let project = |p: V3| {
        let V3(x, y, z) = p.sub(center);
        let dot = |a: V3| x as f64 * a.0 as f64 + y as f64 * a.1 as f64 + z as f64 * a.2 as f64;
        (dot(u), dot(v))
    };
    let Some(&last) = outer.last() else { return false; };
    let (mut xj, mut yj) = project(last);
    let mut inside = false;
    for &p in outer {
        let (xi, yi) = project(p);
        if (yi > 0.0) != (yj > 0.0) && 0.0 < (xj - xi) * (0.0 - yi) / (yj - yi + 1e-30) + xi {
            inside = !inside;
        }
        (xj, yj) = (xi, yi);
    }
    inside
}

pub fn face_geometry(pos: &[V3], rings: &[&[u32]], h: Hypot, compensated: bool) -> FaceGeom {
    let outer = rings[0];
    if outer.len() < 3 {
        return FaceGeom { normal: V3(0.0, 0.0, 1.0), ln: 0.0, centroid: None, tris: Triangles::Empty,
                          unit: V3(0.0, 0.0, 1.0), tris_unit: None };
    }
    let points = outer.iter().map(|&i| pos[i as usize]);
    let n_raw = newell(points.clone());
    let ln = length(n_raw, h);
    let normal = if (ln as f64) > 1e-9 { n_raw.div(ln) } else { V3(0.0, 0.0, 1.0) };
    let unit = if (ln as f64) > 1e-9 { normalized_with_length(n_raw, ln) } else { V3(0.0, 0.0, 1.0) };
    let centroid = loop_centroid(points, compensated);
    // core.triangulate.triangulate(loop, holes, normal), and again with
    // the unit normal when that is another vector.
    let tris = triangles(pos, rings, normal, h);
    let same = unit.0.to_bits() == normal.0.to_bits() && unit.1.to_bits() == normal.1.to_bits()
        && unit.2.to_bits() == normal.2.to_bits();
    let tris_unit = if same || (outer.len() == 3 && rings.len() == 1) {
        None
    } else {
        Some(triangles(pos, rings, unit, h))
    };
    FaceGeom { normal, ln, centroid: Some(centroid), tris, unit, tris_unit }
}


#[cfg(test)]
mod tests {
    use super::{fold_planar, length, outline_planar, triangle_area, Hypot, V3};

    #[test]
    fn edit_plane_is_not_the_display_plane() {
        assert!(!fold_planar(&[[0.; 3]; 4], 1e-3, 1e-5));
        let mut q = [[0., 0., 0.], [2., 0., 0.], [0., 1., 0.], [0.5, 0.25, 1. / 1024.]];
        let height = f64::from(q[3][2]);
        assert!(fold_planar(&q, height, 1e-5));
        assert!(!fold_planar(&q, height.next_down(), 1e-5));
        q[3][2] = f32::NAN;
        assert!(!fold_planar(&q, f64::INFINITY, 1e-5));
    }

    #[test]
    fn outline_checks_all_rings_in_order() {
        let mut pts = [V3(0., 0., 0.), V3(1., 0., 0.), V3(0., 1., 0.), V3(0.2, 0.2, 0.)];
        assert_eq!(outline_planar(&pts, None), Some(true));
        pts[3].2 = 1e-4;
        assert_eq!(outline_planar(&pts, None), None);
        for h in [Hypot::LibStdCxx, Hypot::Msvc, Hypot::LibCxx] {
            let mut face = pts;
            assert_eq!(outline_planar(&face, Some(h)), Some(true));
            face[3].2 = 1e-4_f32.next_up();
            assert_eq!(outline_planar(&face, Some(h)), Some(false));
            face[1].0 = 2e-6;
            assert_eq!(outline_planar(&face, Some(h)), Some(true));
        }
    }

    #[test]
    fn outline_uses_the_first_cross_even_for_three_corners() {
        let pts = [V3(0., 0., 0.), V3(4096., 3072., 0.), V3(0., 0., 1.)];
        assert_eq!(outline_planar(&pts, Some(Hypot::Msvc)), Some(true));
        assert_eq!(outline_planar(&pts, Some(Hypot::LibStdCxx)), Some(true));
        // FMA leaves a non-zero z component in the very first cross.
        assert_eq!(outline_planar(&pts, Some(Hypot::LibCxx)), Some(false));
    }

    #[test]
    fn drawing_area_preserves_winding_and_sliver_threshold() {
        let a = [0., 0., 0.];
        let b = [0., 0., 1.];
        let c = [2e-9f32, 0., 1.];
        let d = [c[0].next_up(), 0., 1.];
        assert!(triangle_area([a, b, c]) < 1e-9);
        assert!(triangle_area([a, b, d]) >= 1e-9);
        assert_eq!(triangle_area([a, d, b]), triangle_area([a, b, d]));
        assert_eq!(triangle_area([a, b, b]), 0.);
    }

    #[test]
    fn libcxx_matches_arm64_qt_bits() {
        // QVector3D::length() in the macOS arm64 PySide6 6.11.2 wheel.
        // The first two distinguish fused arithmetic from f32/f64 sums;
        // the extremes distinguish the older unscaled libc++ implementation.
        let cases = [
            ([0xbf85802d, 0x3dfb2989, 0xbdbf4792], 0x3f86f375),
            ([0x3f2469ae, 0x3f9ce7e8, 0xbea43c7d], 0x3fb5d537),
            ([0x3f800000, 0x40000000, 0x40400000], 0x406f7751),
            ([0, 0x80000000, 0], 0),
            ([0x7149f2ca, 0xf1c9f2ca, 0x72177617], 0x7f800000),
            ([0x0da24260, 0x8e224260, 0x0e736390], 0),
            ([1, 1, 1], 0),
        ];
        for (input, expected) in cases {
            let [x, y, z] = input.map(f32::from_bits);
            assert_eq!(length(V3(x, y, z), Hypot::LibCxx).to_bits(), expected);
        }
    }
}
