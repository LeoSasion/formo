// SPDX-License-Identifier: GPL-3.0-or-later
//! Construction of a terrain surface from ordered plan points.

use std::collections::HashMap;

use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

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
enum Operation {
    Product,
    Quotient,
    Power,
    Square,
}

impl Operation {
    #[inline]
    fn compute(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Product => x * y,
            Self::Quotient => x / y,
            Self::Power => crate::scalar_pow(x, y),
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
fn triangulate(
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

#[pyfunction]
#[pyo3(signature = (points, order, *, check_underflow=None))]
pub(crate) fn survey_delaunay(
    py: Python<'_>,
    points: PyReadonlyArray2<'_, f64>,
    order: PyReadonlyArray1<'_, i64>,
    check_underflow: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<(usize, usize, usize)>> {
    let indices = order.as_slice()?;
    let n = indices.len();
    if points.shape() != [n + 3, 2] || !points.is_c_contiguous() {
        return Err(PyValueError::new_err(
            "expected plan points and three enclosing vertices",
        ));
    }
    let points = points.as_slice()?.as_chunks::<2>().0;
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    for &i in indices {
        let i = i as usize;
        if i >= n || std::mem::replace(&mut seen[i], true) {
            return Err(PyValueError::new_err(
                "expected a permutation of the survey points",
            ));
        }
        order.push(i);
    }
    let triangles = if let Some(check) = check_underflow {
        // Only ask NumPy about potentially inexact subnormal operations.
        // It owns the caller's thread-local policy (raise/warn/call/etc.).
        let mut error = None;
        // A geometrically irrelevant circle can still signal a numerical
        // event on the other axis. Preserve every diagnostic evaluation.
        let rows = triangulate(points, &order, false, |kind, x, y| {
            let result = kind.compute(x, y);
            if x != 0.0 && y != 0.0 && result.abs() < f64::MIN_POSITIVE && error.is_none() {
                let name = match kind {
                    Operation::Product => "multiply",
                    Operation::Quotient => "divide",
                    Operation::Power => "power",
                    Operation::Square => "square",
                };
                error = check.call1((name, x, y)).err();
            }
            result
        });
        if let Some(error) = error {
            return Err(error);
        }
        rows
    } else {
        py.detach(|| triangulate(points, &order, true, Operation::compute))
    };
    Ok(triangles.into_iter().map(|[a, b, c]| (a, b, c)).collect())
}

type Bounds = (f64, f64, f64, f64);
type TerrainFace = (usize, Bounds);

/// Read the original face sequence without mutating the mesh. Use the outer
/// ring for both the Newell normal and the footprint, as Face.normal does.
/// The extrema are left-biased: signed zeros and NaNs follow min/max in Python.
#[pyfunction(signature=(loops,clip,upward,hypot=None,*,qt_vector=None))]
pub(crate) fn terrain_faces(
    loops: Vec<Vec<[f32; 3]>>,
    clip: Bounds,
    upward: f64,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<TerrainFace>> {
    use crate::facegeom::{length, mesh_normal_from_newell, newell, V3};
    let (x0, y0, x1, y1) = clip;
    let h = hypot.map(crate::hypot_of).transpose()?;
    let mut rows = Vec::new();
    for (i, points) in loops.iter().enumerate() {
        let Some(&[mut left, mut bottom, _]) = points.first() else {
            return Err(PyValueError::new_err("expected a nonempty outer ring"));
        };
        let (mut right, mut top) = (left, bottom);
        for &[x, y, _] in &points[1..] {
            if x < left {
                left = x
            }
            if x > right {
                right = x
            }
            if y < bottom {
                bottom = y
            }
            if y > top {
                top = y
            }
        }
        let [a, b, c, d] = [left, bottom, right, top].map(f64::from);
        if c < x0 || a > x1 || d < y0 || b > y1 {
            continue;
        }
        let z = if points.len() >= 3 {
            let n = newell(points.iter().map(|&[x, y, z]| V3(x, y, z)));
            let len = if let Some(mode) = h {
                length(n, mode)
            } else {
                let ty =
                    qt_vector.ok_or_else(|| PyValueError::new_err("expected a Qt vector type"))?;
                ty.call1((n.0, n.1, n.2))?
                    .call_method0("length")?
                    .extract()?
            };
            mesh_normal_from_newell(n, len).2
        } else {
            1.
        };
        if f64::from(z) <= upward {
            continue;
        }
        rows.push((i, (a, b, c, d)));
    }
    Ok(rows)
}

type Segment3 = [[f64; 3]; 2];

/// Intersections of the plan line with the mesh edges in encounter order.
/// Keep endpoint hits: the caller's snap distance is in world units.
#[pyfunction]
pub(crate) fn terrain_intersections(
    py: Python<'_>,
    line: [f64; 4],
    edges: Vec<Segment3>,
) -> Vec<(usize, f64, f64)> {
    let [ax, ay, bx, by] = line;
    let (rx, ry) = (bx - ax, by - ay);
    py.detach(|| {
        let mut out = Vec::new();
        for (k, &[[x, y, _], [u, v, _]]) in edges.iter().enumerate() {
            let (sx, sy) = (u - x, v - y);
            let den = rx * sy - ry * sx;
            if den.abs() < 1e-14 {
                continue;
            }
            let (qx, qy) = (x - ax, y - ay);
            let t = (qx * sy - qy * sx) / den;
            let s = (qx * ry - qy * rx) / den;
            if t < 0. || t > 1. || s < 0. || s > 1. {
                continue;
            }
            out.push((k, t, s));
        }
        out
    })
}

/// Unclipped parameter and residual to the closest point on each segment.
/// Preserve CPython's hypot at the final snap threshold.
#[pyfunction]
pub(crate) fn terrain_projections(
    py: Python<'_>,
    axes: Vec<Segment3>,
    points: Vec<Point>,
) -> PyResult<Vec<(f64, f64, f64)>> {
    if axes.len() != 1 && axes.len() != points.len() {
        return Err(PyValueError::new_err("expected one or per-point XY axis"));
    }
    Ok(py.detach(|| {
        axes.iter()
            .cycle()
            .zip(&points)
            .map(|(&[[a, b, _], [c, d, _]], &[x, y])| {
                let (dx, dy) = (c - a, d - b);
                let l2 = dx * dx + dy * dy;
                if l2 < 1e-24 {
                    return (0., x - a, y - b);
                }
                let t = ((x - a) * dx + (y - b) * dy) / l2;
                // Python max(0., min(1., t)) picks 1. for NaN and +0. on ties.
                let u = if t.is_nan() { 1. } else { t.clamp(0., 1.) };
                let u = if u == 0. { 0. } else { u };
                (t, x - (a + dx * u), y - (b + dy * u))
            })
            .collect()
    }))
}

fn cosine_weight(angle: f64) -> f64 {
    0.5 * (1. + crate::cos(angle))
}

#[pyfunction]
pub(crate) fn terrain_weight(py: Python<'_>, angle: f64) -> PyResult<f64> {
    // A scalar with unbounded input can overflow before the division.
    // Preserve the domain error of the running interpreter.
    if angle.is_infinite() {
        return py.import("math")?.call_method1("cos", (angle,))?.extract();
    }
    Ok(cosine_weight(angle))
}

#[pyfunction]
pub(crate) fn terrain_lifts(
    py: Python<'_>,
    points: Vec<[f32; 3]>,
    center: [f32; 3],
    radius: f64,
    r2: f64,
    height: f64,
) -> Vec<(usize, f32)> {
    let mut out = Vec::new();
    if radius <= 0. || height.abs() < 1e-9 {
        return out;
    }
    let [cx, cy, _] = center.map(f64::from);
    py.detach(move || {
        for (i, [x, y, _]) in points.into_iter().enumerate() {
            let d2 =
                crate::scalar_pow(f64::from(x) - cx, 2.) + crate::scalar_pow(f64::from(y) - cy, 2.);
            if d2 >= r2 {
                continue;
            }
            let d = d2.sqrt();
            let w = if d >= radius {
                0.
            } else {
                cosine_weight(std::f64::consts::PI * d / radius)
            };
            let rise = w * height;
            if rise.abs() < 1e-9 {
                continue;
            }
            out.push((i, rise as f32));
        }
        out
    })
}

fn along((x, y): (f64, f64), (u, v): (f64, f64), seg: f64, offset: f64) -> (f64, f64) {
    let t = if seg > 1e-12 { offset / seg } else { 0. };
    (x + (u - x) * t, y + (v - y) * t)
}

fn interpolate(
    nodes: &[(f64, f64)],
    lengths: &[f64],
    stations: &[f64],
) -> Result<Vec<(f64, f64)>, &'static str> {
    if lengths.len() != nodes.len().saturating_sub(1) {
        return Err("expected two coordinates per node and one length per segment");
    }
    if lengths.iter().any(|&d| d < 0.0) {
        return Err("invalid negative segment length");
    }
    let (Some(&first), Some(&last)) = (nodes.first(), nodes.last()) else {
        return Ok(vec![(0., 0.); stations.len()]);
    };
    let mut result = Vec::with_capacity(stations.len());
    let (mut index, mut acc) = (0, 0.);
    for &s in stations {
        if s <= 0. {
            result.push(first);
            continue;
        }
        if s.is_nan() {
            result.push(last);
            continue;
        }
        // When queries go back to a prior segment, include the shared endpoint
        // on its left, exactly as a fresh scan from the first node would do.
        if s <= acc || f64::is_nan(acc) {
            index = 0;
            acc = 0.;
        }
        let mut point = last;
        while index < lengths.len() {
            let seg = lengths[index];
            let end = acc + seg;
            if end >= s {
                point = along(nodes[index], nodes[index + 1], seg, s - acc);
                break;
            }
            index += 1;
            acc = end;
        }
        result.push(point);
    }
    Ok(result)
}

/// A single interactive query has already selected a segment in the host,
/// keeping Python's exact comparison to integer stations and lazy access.
#[pyfunction]
pub(crate) fn profile_point<'py>(
    py: Python<'py>,
    a: (f64, f64),
    b: (f64, f64),
    segment: f64,
    offset: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    use pyo3::types::PyFloat;
    if offset.is_exact_instance_of::<PyFloat>() {
        return Ok(along(a, b, segment, offset.extract()?)
            .into_pyobject(py)?
            .into_any());
    }
    // Nonstandard numeric scalars (e.g. numpy.float32) implement the
    // operators themselves. Preserve their precision and result type.
    let t = offset.div(segment)?;
    let component = |x: f64, u: f64| PyFloat::new(py, x).add(PyFloat::new(py, u - x).mul(&t)?);
    Ok((component(a.0, b.0)?, component(a.1, b.1)?)
        .into_pyobject(py)?
        .into_any())
}

/// The host measures edges with math.hypot. Reuse their binary64 values
/// as the cursor advances so station ties match independent scalar queries.
#[pyfunction]
pub(crate) fn profile_stations(
    nodes: Vec<(f64, f64)>,
    lengths: Vec<f64>,
    stations: Vec<f64>,
) -> PyResult<Vec<(f64, f64)>> {
    interpolate(&nodes, &lengths, &stations).map_err(PyValueError::new_err)
}

#[cfg(test)]
mod station_tests {
    use super::interpolate;
    const POINTS: [(f64, f64); 3] = [(0., 0.), (1., 0.), (3., 0.)];
    #[test]
    fn nonfinite_and_unordered_queries_preserve_first_hit() {
        let got = interpolate(&POINTS, &[1., f64::NAN], &[2., f64::NAN, 0.5, 2., 0.25]).unwrap();
        assert_eq!(got, [(3., 0.), (3., 0.), (0.5, 0.), (3., 0.), (0.25, 0.)]);
        let got = interpolate(
            &POINTS,
            &[1., f64::INFINITY],
            &[2., f64::INFINITY, 1., f64::NEG_INFINITY],
        )
        .unwrap();
        assert_eq!(got[0], (1., 0.));
        assert!(got[1].0.is_nan() && got[1].1.is_nan());
        assert_eq!(got[2..], [(1., 0.), (0., 0.)]);
    }
    #[test]
    fn backtracking_to_a_tiny_segment_uses_its_start() {
        let got = interpolate(&POINTS, &[1e-12, 1.], &[0.5, 1e-12, 3., 1e-12]).unwrap();
        assert_eq!(got[1], POINTS[0]);
        assert_eq!(got[2], POINTS[2]);
        assert_eq!(got[3], POINTS[0]);
        assert!(interpolate(&[], &[-1.], &[]).is_err());
        assert!(interpolate(&POINTS, &[0., -1.], &[]).is_err());
    }
}

type Candidates = (usize, Vec<i64>, Vec<i64>);

fn profile_candidates(
    cells: &[i64],
    starts: &[i64],
    queries: &[i64],
    begin: i64,
    budget: i64,
) -> Result<Candidates, &'static str> {
    let invalid = "invalid survey batch";
    let mut next = usize::try_from(begin).map_err(|_| invalid)?;
    if next > queries.len() || budget <= 0 {
        return Err(invalid);
    }
    let limit = usize::try_from(budget).unwrap_or(usize::MAX);
    let mut rays = Vec::new();
    let mut ids = Vec::new();
    for (pos, &key) in queries.iter().enumerate().skip(next) {
        if key != -1 {
            let outside = "invalid survey cell";
            let cell = usize::try_from(key).map_err(|_| outside)?;
            if cell >= starts.len().saturating_sub(1) {
                return Err(outside);
            }
            let broken = "invalid survey index";
            let a = usize::try_from(starts[cell]).map_err(|_| broken)?;
            let b = usize::try_from(starts[cell + 1]).map_err(|_| broken)?;
            let block = cells.get(a..b).ok_or(broken)?;
            // Never split a single ray across blocks. A ray can exceed the
            // target but must still be processed to guarantee progress.
            if !ids.is_empty() && ids.len().saturating_add(block.len()) > limit {
                break;
            }
            if block.iter().any(|&id| id < 0) {
                return Err("negative survey candidate");
            }
            rays.extend(std::iter::repeat_n(pos as i64, block.len()));
            ids.extend_from_slice(block);
        }
        next = pos + 1;
    }
    Ok((next, rays, ids))
}

type CellHits<'py> = (
    usize,
    Bound<'py, numpy::PyArray1<i64>>,
    Bound<'py, numpy::PyArray1<i64>>,
);

/// Expand the existing signed plan grid in bounded blocks, without sorting
/// the queries or changing any ties in a cell's triangle order.
#[pyfunction]
pub(crate) fn profile_cells<'py>(
    py: Python<'py>,
    cells: PyReadonlyArray1<'py, i64>,
    starts: PyReadonlyArray1<'py, i64>,
    queries: Vec<i64>,
    begin: i64,
    budget: i64,
) -> PyResult<CellHits<'py>> {
    let (end, rays, ids) = profile_candidates(
        cells.as_slice()?,
        starts.as_slice()?,
        &queries,
        begin,
        budget,
    )
    .map_err(PyValueError::new_err)?;
    Ok((
        end,
        numpy::PyArray1::from_vec(py, rays),
        numpy::PyArray1::from_vec(py, ids),
    ))
}

#[cfg(test)]
mod cell_tests {
    use super::profile_candidates;
    #[test]
    fn dense_rays_are_never_split() {
        let q = [0, -1, 1];
        let first = profile_candidates(&[7, 8], &[0, 2, 2], &q, 0, 1).unwrap();
        assert_eq!(first, (2, vec![0, 0], vec![7, 8]));
        assert_eq!(
            profile_candidates(&[7, 8], &[0, 2, 2], &q, 2, 1).unwrap(),
            (3, vec![], vec![])
        );
    }
    #[test]
    fn validate_the_range_before_testing_the_budget() {
        assert_eq!(
            profile_candidates(&[7], &[0, 1, 2], &[0, 1], 0, 1),
            Err("invalid survey index")
        );
        assert_eq!(
            profile_candidates(&[7], &[0, 1], &[0, 1], 0, 1),
            Err("invalid survey cell")
        );
        assert_eq!(
            profile_candidates(&[7, -1], &[0, 2], &[0], 0, 1),
            Err("negative survey candidate")
        );
        assert_eq!(
            profile_candidates(&[7, -1], &[0, 1, 2], &[0, 1], 0, 1).unwrap(),
            (1, vec![0], vec![7])
        );
    }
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
