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

#[cfg(test)]
mod tests {
    use super::*;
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
