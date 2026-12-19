// SPDX-License-Identifier: GPL-3.0-or-later
//! Paper-space clipping for patterned layers, independent of the scene camera.
use pyo3::{
    prelude::*,
    types::{PyFloat, PyInt, PyList, PyTuple},
};
type P = (f64, f64);

/// Clipping uses binary64 for generated marks. A scalar may instead
/// implement its own rounding/precision via Python's number protocol.
trait Number: Clone {
    type Error;
    fn num(&self, x: f64) -> Self;
    fn plus(&self, b: &Self) -> Result<Self, Self::Error>;
    fn minus(&self, b: &Self) -> Result<Self, Self::Error>;
    fn times(&self, b: &Self) -> Result<Self, Self::Error>;
    fn over(&self, b: &Self) -> Result<Self, Self::Error>;
    fn below(&self, b: &Self) -> Result<bool, Self::Error>;
    fn at_most(&self, b: &Self) -> Result<bool, Self::Error>;
    fn small(&self, tol: f64) -> Result<bool, Self::Error>;
    fn sorted(values: &mut Vec<Self>) -> Result<(), Self::Error>;
}

impl Number for f64 {
    type Error = std::convert::Infallible;
    fn num(&self, x: f64) -> Self {
        x
    }
    fn plus(&self, b: &Self) -> Result<Self, Self::Error> {
        Ok(self + b)
    }
    fn minus(&self, b: &Self) -> Result<Self, Self::Error> {
        Ok(self - b)
    }
    fn times(&self, b: &Self) -> Result<Self, Self::Error> {
        Ok(self * b)
    }
    fn over(&self, b: &Self) -> Result<Self, Self::Error> {
        Ok(self / b)
    }
    fn below(&self, b: &Self) -> Result<bool, Self::Error> {
        Ok(self < b)
    }
    fn at_most(&self, b: &Self) -> Result<bool, Self::Error> {
        Ok(self <= b)
    }
    fn small(&self, tol: f64) -> Result<bool, Self::Error> {
        Ok(self.abs() < tol)
    }
    fn sorted(values: &mut Vec<Self>) -> Result<(), Self::Error> {
        // Only finite, interior parameters join 0 and 1.
        values.sort_unstable_by(f64::total_cmp);
        Ok(())
    }
}

struct Border<'a> {
    points: &'a [P],
    min: [f64; 2],
    max: [f64; 2],
}

impl<'a> Border<'a> {
    fn new(points: &'a [P]) -> Self {
        let mut min = [points[0].0, points[0].1];
        let mut max = min;
        for &(x, y) in &points[1..] {
            for (k, v) in [x, y].into_iter().enumerate() {
                if v < min[k] {
                    min[k] = v
                }
                if v > max[k] {
                    max[k] = v
                }
            }
        }
        Self { points, min, max }
    }
    fn edges(&self) -> impl Iterator<Item = (P, P)> + '_ {
        self.points
            .iter()
            .copied()
            .zip(self.points[1..].iter().chain(&self.points[..1]).copied())
    }
    fn contains<N: Number>(&self, x: &N, y: &N) -> Result<bool, N::Error> {
        for (k, t) in [x, y].into_iter().enumerate() {
            if !t.num(self.min[k]).at_most(t)? || !t.at_most(&t.num(self.max[k]))? {
                return Ok(false);
            }
        }
        let mut odd = false;
        for ((ax, ay), (bx, by)) in self.edges() {
            if y.below(&y.num(ay))? != y.below(&y.num(by))? {
                let crossing = y
                    .minus(&y.num(ay))?
                    .times(&y.num(bx - ax))?
                    .over(&y.num(by - ay))?;
                if x.below(&x.num(ax).plus(&crossing)?)? {
                    odd = !odd
                }
            }
        }
        Ok(odd)
    }
}

/// Even–odd fill. Preserve input direction and the two different tests
/// for a near-parallel edge and for a negligible interval along a mark.
fn clip_mark<N: Number>(
    rings: &[Border<'_>],
    [x, y, u, v]: [N; 4],
    ts: &mut Vec<N>,
    out: &mut Vec<[N; 4]>,
) -> Result<(), N::Error> {
    let dx = u.minus(&x)?;
    let dy = v.minus(&y)?;
    let left = if u.below(&x)? { &u } else { &x };
    let right = if x.below(&u)? { &u } else { &x };
    let low = if v.below(&y)? { &v } else { &y };
    let high = if y.below(&v)? { &v } else { &y };
    let c = |n| x.num(n);
    ts.clear();
    ts.extend([c(0.), c(1.)]);
    for ring in rings {
        if right.below(&c(ring.min[0]))?
            || c(ring.max[0]).below(left)?
            || high.below(&c(ring.min[1]))?
            || c(ring.max[1]).below(low)?
        {
            continue;
        }
        for ((ax, ay), (bx, by)) in ring.edges() {
            let ex = c(bx - ax);
            let ey = c(by - ay);
            let den = dx.times(&ey)?.minus(&dy.times(&ex)?)?;
            if den.small(1e-12)? {
                continue;
            }
            let rx = c(ax).minus(&x)?;
            let ry = c(ay).minus(&y)?;
            let t = rx.times(&ey)?.minus(&ry.times(&ex)?)?.over(&den)?;
            let s = rx.times(&dy)?.minus(&ry.times(&dx)?)?.over(&den)?;
            if c(0.).below(&t)?
                && t.below(&c(1.))?
                && c(-1e-9).at_most(&s)?
                && s.at_most(&c(1. + 1e-9))?
            {
                ts.push(t);
            }
        }
    }
    N::sorted(ts)?;
    let at = |a: &N, d: &N, t: &N| a.plus(&d.times(t)?);
    for pair in ts.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.minus(a)?.below(&c(1e-9))? {
            continue;
        }
        let mid = a.plus(b)?.over(&c(2.))?;
        let px = at(&x, &dx, &mid)?;
        let py = at(&y, &dy, &mid)?;
        let mut odd = false;
        for r in rings {
            odd ^= r.contains(&px, &py)?;
        }
        if odd {
            out.push([
                at(&x, &dx, a)?,
                at(&y, &dy, a)?,
                at(&x, &dx, b)?,
                at(&y, &dy, b)?,
            ]);
        }
    }
    Ok(())
}

impl<'py> Number for Bound<'py, PyAny> {
    type Error = PyErr;
    fn num(&self, x: f64) -> Self {
        PyFloat::new(self.py(), x).into_any()
    }
    fn plus(&self, b: &Self) -> PyResult<Self> {
        self.add(b)
    }
    fn minus(&self, b: &Self) -> PyResult<Self> {
        self.sub(b)
    }
    fn times(&self, b: &Self) -> PyResult<Self> {
        self.mul(b)
    }
    fn over(&self, b: &Self) -> PyResult<Self> {
        self.div(b)
    }
    fn below(&self, b: &Self) -> PyResult<bool> {
        self.lt(b)
    }
    fn at_most(&self, b: &Self) -> PyResult<bool> {
        self.le(b)
    }
    fn small(&self, tol: f64) -> PyResult<bool> {
        self.abs()?.lt(tol)
    }
    fn sorted(values: &mut Vec<Self>) -> PyResult<()> {
        if values.len() > 2 {
            let rows = PyList::new(values[0].py(), values.iter())?;
            rows.sort()?;
            values.clear();
            values.extend(rows.iter());
        }
        Ok(())
    }
}

type Mark = (f64, f64, f64, f64);

/// Iterate once, handling each line before advancing a caller-supplied
/// generator. Generated marks take the unboxed path. Use the same clipping
/// kernel with Python operations for large integers and NumPy float32.
#[pyfunction]
pub(crate) fn clip_hatch_marks<'py>(
    py: Python<'py>,
    lines: &Bound<'py, PyAny>,
    rings: Vec<Vec<P>>,
) -> PyResult<Bound<'py, PyList>> {
    let bounds: Vec<_> = rings
        .iter()
        .filter(|r| !r.is_empty())
        .map(|r| Border::new(r))
        .collect();
    let output = PyList::empty(py);
    let mut knots = Vec::new();
    let mut scratch = Vec::new();
    for line in lines.try_iter()? {
        let line = line?;
        let row = line.cast::<PyTuple>()?;
        // Both inputs and their difference must be exactly representable.
        if row.len() == 4
            && row.iter().all(|x| {
                x.is_exact_instance_of::<PyFloat>()
                    || x.is_exact_instance_of::<PyInt>()
                        && x.extract::<i64>()
                            .is_ok_and(|v| v.unsigned_abs() <= 1 << 52)
            })
        {
            let (x, y, u, v): Mark = row.extract()?;
            let Ok(()) = clip_mark(&bounds, [x, y, u, v], &mut knots, &mut scratch);
            for [a, b, c, d] in scratch.drain(..) {
                output.append((a, b, c, d))?;
            }
        } else {
            let mut pieces = Vec::new();
            clip_mark(
                &bounds,
                row.extract::<[Bound<'py, PyAny>; 4]>()?,
                &mut Vec::new(),
                &mut pieces,
            )?;
            for [a, b, c, d] in pieces {
                output.append((a, b, c, d))?;
            }
        }
    }
    Ok(output)
}

type Edge = [f64; 4];
type Strip = [f64; 6];

fn x_at([ax, ay, bx, by]: Edge, y: f64) -> f64 {
    ax + (y - ay) * (bx - ax) / (by - ay)
}

/// A NaN key makes less-than a partial order. Let Python do exactly the
/// original list sort on those rare rows, in the original edge order.
fn sort_nan(row: &mut Vec<(f64, usize)>) -> PyResult<()> {
    row.sort_unstable_by_key(|p| p.1);
    Python::attach(|py| {
        let values = PyList::new(py, row.iter().copied())?;
        // Tuple ordering takes a different comparison path on some Python
        // builds. The original sorted the edges using only their float key.
        let kwargs = pyo3::types::PyDict::new(py);
        let x = py.import("operator")?.getattr("itemgetter")?.call1((0,))?;
        kwargs.set_item("key", x)?;
        values.call_method("sort", (), Some(&kwargs))?;
        *row = values.extract()?;
        Ok(())
    })
}

/// Sweep the strip midpoints. An edge touching a midpoint at either end
/// is not live. Reset after a reversed pair of heights in a direct call.
fn strips(edges: &[Edge], levels: &[f64]) -> PyResult<Vec<Strip>> {
    let mut starts = Vec::new();
    for (i, &[_, a, _, b]) in edges.iter().enumerate() {
        if (a - b).abs() > 1e-12 {
            starts.push((a.min(b), a.max(b), i));
        }
    }
    starts.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut next = 0;
    let mut previous = f64::NEG_INFINITY;
    let mut active: Vec<(f64, usize)> = Vec::new();
    let mut row = Vec::new();
    let mut result = Vec::new();
    for &[y0, y1] in levels.array_windows::<2>() {
        if y1 - y0 < 1e-12 {
            continue;
        }
        let mid = (y0 + y1) / 2.0;
        if !mid.is_finite() {
            continue;
        }
        if mid < previous {
            next = 0;
            active.clear();
        }
        previous = mid;
        active.retain(|&(end, _)| mid < end);
        while next < starts.len() && starts[next].0 < mid {
            let (_, end, i) = starts[next];
            if mid < end {
                active.push((end, i));
            }
            next += 1;
        }
        row.clear();
        row.extend(active.iter().map(|&(_, i)| (x_at(edges[i], mid), i)));
        if row.iter().any(|p| p.0.is_nan()) {
            sort_nan(&mut row)?;
        } else {
            // Stable ties include +0 and -0. Sweep insertion order may
            // differ from the order in which the original edges appeared.
            row.sort_unstable_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
        }
        for &[(_, i), (_, j)] in row.as_chunks::<2>().0 {
            let (left, right) = (edges[i], edges[j]);
            result.push([
                x_at(left, y0),
                x_at(right, y0),
                y0,
                x_at(left, y1),
                x_at(right, y1),
                y1,
            ]);
        }
    }
    Ok(result)
}

type Quad = (P, P, P, P);

/// Paper SOLIDs need the horizontal vertex levels, even those contributed
/// only by flat edges. Python keeps its existing set semantics for signed
/// zero and non-finite heights and sends the sorted levels once.
#[pyfunction(signature = (rings, levels, *, model_scale=None, packed=false))]
pub(crate) fn fill_quads<'py>(
    py: Python<'py>,
    rings: Vec<Vec<P>>,
    levels: Vec<f64>,
    model_scale: Option<f64>,
    packed: bool,
) -> PyResult<Bound<'py, PyAny>> {
    use numpy::{PyArray1, PyArrayMethods};

    let rows = py.detach(|| {
        let mut edges = Vec::new();
        for ring in rings {
            for (&(ax, ay), &(bx, by)) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                edges.push([ax, ay, bx, by]);
            }
        }
        let rows = strips(&edges, &levels)?;
        if model_scale == Some(0.0) && !rows.is_empty() {
            return Err(pyo3::exceptions::PyZeroDivisionError::new_err(
                "float division by zero",
            ));
        }
        Ok(rows)
    })?;
    let quads = rows.into_iter().map(|[a, b, y0, c, d, y1]| -> Quad {
        match model_scale {
            // The sheet has its y axis down. Keep Python's division
            // (not multiplication by a precomputed reciprocal).
            Some(k) => (
                (c / k, -y1 / k),
                (d / k, -y1 / k),
                (a / k, -y0 / k),
                (b / k, -y0 / k),
            ),
            None => ((a, y0), (b, y0), (c, y1), (d, y1)),
        }
    });
    if packed {
        let n = quads.len();
        let values = quads
            .flat_map(|((a, b), (c, d), (e, f), (g, h))| [a, b, c, d, e, f, g, h])
            .collect();
        return Ok(PyArray1::from_vec(py, values)
            .reshape([n, 4, 2])?
            .into_any());
    }
    Ok(PyList::new(py, quads)?.into_any())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_and_source_order_win_ties() {
        let e = [[0., 0., 2., 2.], [3., -1., 0., 2.], [2., 2., 3., 2.]];
        let rows = strips(&e, &[0., 2.]).unwrap();
        assert_eq!(rows, [[0., 2., 0., 2., 0., 2.]]);
        let rows = strips(&e, &[-0., 0., 1e-14, 2.]).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][2], 1e-14);
    }

    #[test]
    fn omit_only_short_strips_and_ignore_unpaired_last_edge() {
        let e = [[1., -1., 1., 1.], [3., -1., 3., 1.], [6., -1., 6., 1.]];
        let rows = strips(&e, &[-0., 1e-12]).unwrap();
        assert_eq!(rows, [[1., 3., 0., 1., 3., 1e-12]]);
        assert!(rows[0][2].is_sign_negative());
        assert!(strips(&e, &[1., 2., 3.]).unwrap().is_empty());
    }

    #[test]
    fn isolated_tiny_edges_split_the_strips_but_are_not_live() {
        let e = [[0., -1., 0., 1.], [1., 0., 1., 1e-12], [2., -1., 2., 1.]];
        let rows = strips(&e, &[0., 1e-12, 1.]).unwrap();
        assert_eq!(
            rows,
            [[0., 2., 0., 0., 2., 1e-12], [0., 2., 1e-12, 0., 2., 1.]]
        );
    }

    #[test]
    fn a_hole_is_not_drawn_and_direction_is_preserved() {
        let outside = [(0., 0.), (5., 0.), (5., 5.), (0., 5.)];
        let hole = [(1., 1.), (4., 1.), (4., 4.), (1., 4.)];
        let borders = [Border::new(&outside), Border::new(&hole)];
        let mut out = vec![];
        let Ok(()) = clip_mark(&borders, [6., 2., -2., 2.], &mut vec![], &mut out);
        assert_eq!(out, vec![[5., 2., 4., 2.], [1., 2., 0., 2.]]);
    }
    #[test]
    fn repeated_vertices_and_zero_length_marks() {
        let shape = [(0., 0.), (1., 0.), (1., 0.), (1., 1.), (0., 1.)];
        let border = Border::new(&shape);
        let mut out = vec![];
        let Ok(()) = clip_mark(&[border], [0.5; 4], &mut vec![], &mut out);
        assert_eq!(out, vec![[0.5; 4]]);
    }
}
