// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared by the native survey tools and the Python extension.
use std::collections::HashMap;
type Point = [f64; 2];

#[derive(Clone, Copy)]
struct Circle {
    corners: [usize; 3],
    center: Point,
    limit: f64,
}

// The reference uses NumPy scalar products, quotients and powers,
// but an array ufunc for the squared distances to a new point.
#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Product,
    Quotient,
    Power,
    Square,
}

impl Operation {
    #[inline]
    pub(crate) fn compute(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Product => x * y,
            Self::Quotient => x / y,
            #[cfg(feature = "python")]
            Self::Power => crate::scalar_pow(x, y),
            #[cfg(not(feature = "python"))]
            Self::Power => x.powf(y),
            Self::Square => x * x,
        }
    }
}

fn circle(
    points: &[Point],
    [a, mut b, mut c]: [usize; 3],
    op: &mut impl FnMut(Operation, f64, f64) -> f64,
) -> Circle {
    let mut mul = |x, y| op(Operation::Product, x, y);
    let [ax, ay] = points[a];
    let [bx, by] = points[b];
    let [qx, qy] = points[c];
    if mul(bx - ax, qy - ay) - mul(by - ay, qx - ax) < 0.0 {
        std::mem::swap(&mut b, &mut c);
    }
    let [bx, by] = points[b];
    let [qx, qy] = points[c];
    let d = 2.0 * (mul(ax, by - qy) + mul(bx, qy - ay) + mul(qx, ay - by));
    let (ux, uy, rr) = if d.abs() < 1e-30 {
        (ax, ay, f64::INFINITY)
    } else {
        let a2 = mul(ax, ax) + mul(ay, ay);
        let b2 = mul(bx, bx) + mul(by, by);
        let c2 = mul(qx, qx) + mul(qy, qy);
        let top_x = mul(a2, by - qy) + mul(b2, qy - ay) + mul(c2, ay - by);
        let ux = op(Operation::Quotient, top_x, d);
        let mut mul = |x, y| op(Operation::Product, x, y);
        let top_y = mul(a2, qx - bx) + mul(b2, ax - qx) + mul(c2, bx - ax);
        let uy = op(Operation::Quotient, top_y, d);
        let rr = op(Operation::Power, ax - ux, 2.0) + op(Operation::Power, ay - uy, 2.0);
        (ux, uy, rr)
    };
    Circle {
        corners: [a, b, c],
        center: [ux, uy],
        limit: rr * (1.0 + 1e-12),
    }
}

/// Bowyer–Watson in insertion order. Both the surviving triangles and
/// the cavity rim must be emitted in their original encounter order. A
/// third incidence of an edge gets a fresh position after cancellation.
pub(crate) fn triangulate(
    points: &[Point],
    order: &[usize],
    retire: bool,
    mut op: impl FnMut(Operation, f64, f64) -> f64,
) -> Vec<[usize; 3]> {
    let n = order.len();
    // Sorting rounds x to a column and orders by y within it. The next
    // point in that column can be to the left of the current point.
    let mut left = f64::INFINITY;
    let mut remaining = vec![left; n];
    for (j, &i) in order.iter().enumerate().rev() {
        remaining[j] = left;
        left = left.min(points[i][0]);
    }
    let mut active = vec![(0usize, circle(points, [n, n + 1, n + 2], &mut op))];
    let mut next = 1usize;
    let mut finished = Vec::with_capacity(2 * n);
    let mut rim = Vec::new();
    let mut edges = HashMap::new();
    for (&i, left) in order.iter().zip(remaining) {
        let [px, py] = points[i];
        edges.clear();
        rim.clear();
        active.retain(|&(serial, t)| {
            let [x, y] = t.center;
            if op(Operation::Square, x - px, 2.0) + op(Operation::Square, y - py, 2.0) < t.limit {
                let [a, b, c] = t.corners;
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    let key = (u.min(v), u.max(v));
                    if let Some(idx) = edges.remove(&key) {
                        rim[idx] = None;
                    } else {
                        edges.insert(key, rim.len());
                        rim.push(Some([u, v, i]));
                    }
                }
                false
            } else if retire && x <= left && (x - left).powi(2) >= t.limit {
                // Even the x contribution alone is now outside. Compare
                // squared distances with the same strict boundary as above.
                if t.corners.iter().all(|&v| v < n) {
                    finished.push((serial, t.corners));
                }
                false
            } else {
                true
            }
        });
        for &corners in rim.iter().flatten() {
            active.push((next, circle(points, corners, &mut op)));
            next += 1;
        }
    }
    for (serial, t) in active {
        if t.corners.iter().all(|&v| v < n) {
            finished.push((serial, t.corners));
        }
    }
    finished.sort_unstable_by_key(|&(serial, _)| serial);
    finished.into_iter().map(|(_, corners)| corners).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_radius_keeps_the_original_diagonal_and_order() {
        let p = [
            [-0.5, -0.5],
            [-0.5, 0.5],
            [0.5, -0.5],
            [0.5, 0.5],
            [-1e4, -1e4],
            [1e4, -1e4],
            [0., 1e4],
        ];
        for retire in [false, true] {
            assert_eq!(
                triangulate(&p, &[0, 1, 2, 3], retire, Operation::compute),
                [[1, 0, 3], [0, 2, 3]]
            );
        }
        assert!(circle(
            &[[0., 0.], [0., 1.], [0., 2.]],
            [0, 1, 2],
            &mut Operation::compute
        )
        .limit
        .is_infinite());
    }
}
