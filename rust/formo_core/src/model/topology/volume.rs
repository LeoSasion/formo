// SPDX-License-Identifier: GPL-3.0-or-later
//! Closed-volume tests on the original edges and planar loops. Used before
//! consuming a swept region. A bounding overlap alone cannot prove contact.
use crate::{
    model::{
        explicit::{boundary, plane, project},
        geometry::Point,
        Result,
    },
    planar::{self, XY},
    segment::Projection,
};
use formo_api::Failure;
use sculta_core::math::{Aabb, Vec3};

/// Clip a finite wire to the signed height interval of a sweep. An
/// infinite projection can cross the outline long after the wire has
/// left the working plane. Preserve endpoints already inside the band.
pub(super) fn height_band(
    [a, b]: [Vec3; 2],
    [u, v]: [f64; 2],
    [lo, hi]: [f64; 2],
) -> Option<[Vec3; 2]> {
    if u.min(v) > hi || u.max(v) < lo {
        return None;
    }
    let trim = |point: Vec3, d: f64| {
        let plane = d.clamp(lo, hi);
        if d == plane {
            return point;
        }
        Vec3::from_array(crate::segment::crossing(
            a.to_array(),
            b.to_array(),
            u - plane,
            v - plane,
        ))
    };
    Some([trim(a, u), trim(b, v)])
}

/// Intersect parameter intervals on the finite edge. A zero component
/// constrains the whole segment or none of it, including at the boundary.
pub(super) fn meets_segment(bounds: &Aabb, [a, b]: [Point; 2]) -> bool {
    let mut span = [0., 1.];
    let lo = bounds.min.to_array();
    let hi = bounds.max.to_array();
    for k in 0..3 {
        let d = b[k] - a[k];
        if d == 0. {
            if !(lo[k]..=hi[k]).contains(&a[k]) {
                return false;
            }
            continue;
        }
        let u = (lo[k] - a[k]) / d;
        let v = (hi[k] - a[k]) / d;
        let interval = [u.min(v), u.max(v)];
        let Some(next) = crate::intervals::common(&[span], &[interval], |x| x).next() else {
            return false;
        };
        span = next;
    }
    true
}

pub(super) fn meets_face(bounds: &Aabb, points: &[Point], rings: &[Vec<usize>]) -> Result<bool> {
    let p = |v: usize| Vec3::from_array(points[v]);
    let mut extent = Aabb::empty();
    // An editable face can be slightly warped, including its inner rings.
    for &v in rings.iter().flatten() {
        extent.include(p(v));
    }
    if !extent.overlaps(bounds, 0.) {
        return Ok(false);
    }
    if rings
        .iter()
        .any(|ring| boundary(ring).any(|edge| meets_segment(bounds, edge.map(|v| points[v]))))
    {
        return Ok(true);
    }
    // No boundary enters the box. The plane section is convex and hence
    // either entirely inside the face or entirely outside. Test one point
    // on it, obtained from the extrema of signed distance over the box.
    let (origin, n, axis) = plane(points, &rings[0])?;
    let height = |q: Vec3| (q - origin).dot(n);
    if rings.iter().flatten().any(|&v| height(p(v)).abs() > 1e-10) {
        // The editable format tolerates slightly warped faces. A projection
        // cannot certify a clear swept volume in this case.
        return Ok(true);
    }
    let mut a = bounds.min.to_array();
    let mut b = bounds.max.to_array();
    for (i, s) in n.to_array().into_iter().enumerate() {
        if s < 0. {
            std::mem::swap(&mut a[i], &mut b[i]);
        }
    }
    let [a, b] = [a, b].map(Vec3::from_array);
    let [lo, hi] = [a, b].map(height);
    if lo > 0. || hi < 0. {
        return Ok(false);
    }
    let sample = project((a + (b - a) * (-lo / (hi - lo))).to_array(), axis);
    for (i, ring) in rings.iter().enumerate() {
        let xy = ring
            .iter()
            .map(|&v| project(points[v], axis))
            .collect::<Vec<_>>();
        if planar::inside::<Failure>(&xy, sample, |_, _| Ok(false))? != (i == 0) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn contains(loops: &[Vec<XY>], p: XY) -> Result<bool> {
    for (i, ring) in loops.iter().enumerate() {
        if planar::inside::<Failure>(ring, p, |_, _| Ok(false))? != (i == 0) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) fn near(outline: &[XY], points: &[XY], gap: f64, same_ring: bool) -> bool {
    let xyz = |[x, y]: XY| [x, y, 0.];
    outline
        .iter()
        .zip(outline.iter().cycle().skip(1))
        .enumerate()
        .any(|(i, (&a, &b))| {
            let segment = Projection::new(xyz(a), xyz(b));
            points.iter().enumerate().any(|(j, &p)| {
                (!same_ring || (j != i && j != (i + 1) % outline.len()))
                    && segment.off2(xyz(p)) <= gap * gap
            })
        })
}

/// Projected boundary crossings, small gaps and complete containment are
/// all significant. A loose edge is represented by one two-point path.
pub(super) fn overlaps(
    a: &[Vec<XY>],
    b: &[Vec<XY>],
    swept_interior: bool,
    gap: f64,
) -> Result<bool> {
    for p in a {
        for q in b {
            if planar::outlines_meet(p, q, 1e-12)
                || near(p, q, gap, false)
                || near(q, p, gap, false)
            {
                return Ok(true);
            }
        }
    }
    // Behind the current cap only the retained side walls can move. A
    // separate object strictly inside that hollow is not swept by the cap.
    Ok((swept_interior && contains(a, b[0][0])?) || (b[0].len() >= 3 && contains(b, a[0][0])?))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn region() -> Aabb {
        Aabb {
            min: Vec3::new(-1., -1., -1.),
            max: Vec3::new(1., 1., 1.),
        }
    }
    #[test]
    fn finite_contacts_include_coplanar_boundaries_and_exclude_out_of_range_rays() {
        let b = region();
        for segment in [
            [[0., 1., 0.], [0., 1., 2.]],
            [[-1., -1., 1.], [-2., -3., 1.]],
            [[0., 0., 0.], [0.1, -0.2, 0.3]],
            [[2., 0., 0.], [-2., 0., 0.]],
        ] {
            assert!(meets_segment(&b, segment));
            assert!(meets_segment(&b, [segment[1], segment[0]]));
        }
        assert!(!meets_segment(&b, [[0., 2., 0.], [2., 1., 0.]]));
        assert!(!meets_segment(&b, [[0., 3., 0.], [0., 2., 0.]]));
    }
    #[test]
    fn a_sheet_may_span_the_whole_cut_or_leave_it_clear_through_a_hole() {
        let b = region();
        let points = [
            [-5., -5., -2.],
            [5., -5., 2.],
            [5., 5., 2.],
            [-5., 5., -2.],
            [-2., -2., -0.8],
            [-2., 2., -0.8],
            [2., 2., 0.8],
            [2., -2., 0.8],
        ];
        let mut rings = vec![vec![0, 1, 2, 3]];
        assert!(meets_face(&b, &points, &rings).unwrap());
        rings.push(vec![4, 5, 6, 7]);
        assert!(!meets_face(&b, &points, &rings).unwrap());
        let mut shifted = b;
        shifted.min.x += 1.5;
        shifted.max.x += 1.5;
        assert!(meets_face(&shifted, &points, &rings).unwrap());
    }
}
