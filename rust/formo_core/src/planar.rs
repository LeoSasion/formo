// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared segment and contour predicates. All callers choose their own
//! tolerance and decide whether a boundary counts as an intersection.
pub(crate) type XY = [f64; 2];
pub(crate) fn orientation([x, y]: XY, q: XY, r: XY, eps: f64) -> i8 {
    let v = (q[0] - x) * (r[1] - y) - (q[1] - y) * (r[0] - x);
    if v.abs() < eps {
        0
    } else if v > 0. {
        1
    } else {
        -1
    }
}

fn on_segment(p: XY, q: XY, r: XY, eps: f64) -> bool {
    // Keep the first value on ties or unordered comparisons, as Python does.
    (0..2).all(|i| {
        let lo = if r[i] < p[i] { r[i] } else { p[i] };
        let hi = if r[i] > p[i] { r[i] } else { p[i] };
        lo - eps <= q[i] && q[i] <= hi + eps
    })
}

pub(crate) fn outlines_meet(a: &[XY], b: &[XY], eps: f64) -> bool {
    for i in 0..a.len() {
        let p = a[i];
        let s = a[(i + 1) % a.len()];
        let Some(&first) = b.first() else {
            return false;
        };
        let mut q = first;
        let mut o1 = orientation(p, s, first, eps);
        for &t in b.iter().skip(1).chain(b.first()) {
            let o2 = orientation(p, s, t, eps);
            let o3 = orientation(q, t, p, eps);
            let o4 = orientation(q, t, s, eps);
            if contact([p, s], [q, t], [o1, o2, o3, o4], eps) {
                return true;
            }
            // The next segment starts at t, with the exact same operand order.
            q = t;
            o1 = o2;
        }
    }
    false
}

fn contact([p, s]: [XY; 2], [q, t]: [XY; 2], [o1, o2, o3, o4]: [i8; 4], eps: f64) -> bool {
    (o1 != o2 && o3 != o4)
        || (o1 == 0 && on_segment(p, q, s, eps))
        || (o2 == 0 && on_segment(p, t, s, eps))
        || (o3 == 0 && on_segment(q, p, t, eps))
        || (o4 == 0 && on_segment(q, s, t, eps))
}

pub(crate) fn segments_meet([p, s]: [XY; 2], [q, t]: [XY; 2], eps: f64) -> bool {
    contact(
        [p, s],
        [q, t],
        [
            orientation(p, s, q, eps),
            orientation(p, s, t, eps),
            orientation(q, t, p, eps),
            orientation(q, t, s, eps),
        ],
        eps,
    )
}

/// Apply the same half-open ray predicate to a disjoint ring or a live
/// outline with the host's tolerance and error semantics.
pub(crate) fn inside<E>(
    points: &[XY],
    p: XY,
    on_boundary: impl Fn(XY, XY) -> Result<bool, E>,
) -> Result<bool, E> {
    let Some(mut prev) = points.last().copied() else {
        return Ok(false);
    };
    let mut inside = false;
    let mut prev_above = prev[1] > p[1];
    for &q in points {
        if on_boundary(q, prev)? {
            return Ok(false);
        }
        let above = q[1] > p[1];
        if above != prev_above {
            let x = q[0] + (prev[0] - q[0]) * (p[1] - q[1]) / (prev[1] - q[1]);
            if p[0] < x {
                inside = !inside
            }
        }
        prev = q;
        prev_above = above;
    }
    Ok(inside)
}
