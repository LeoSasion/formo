// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Measure and place each dimension from one pair of resolved endpoints.
//! The owner of a vertex and its edit history stay on the document side.
use crate::facegeom::{length, V3 as V};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

// Suppress a linear frame for degenerate or nearly parallel segments.
fn frame<E>(
    ab: V,
    u: V,
    norm: &impl Fn(V) -> Result<f32, E>,
    dot: &impl Fn(V, V) -> Result<f32, E>,
) -> Result<Option<V>, E> {
    let length = norm(ab)?;
    if f64::from(length) < 1e-9 {
        return Ok(None);
    }
    let d = ab.div(length);
    let e = d.sub(u.mul(dot(d, u)?));
    let extent = norm(e)?;
    if f64::from(extent) < 1e-6 {
        return Ok(None);
    }
    Ok(Some(e.div(extent)))
}

type Projected = (f32, V, V, V, Option<V>);
fn project_row<E>(
    a: V,
    b: V,
    offset: V,
    axis: Option<V>,
    norm: &impl Fn(V) -> Result<f32, E>,
    dot: &impl Fn(V, V) -> Result<f32, E>,
) -> Result<Projected, E> {
    let ab = b.sub(a);
    let linear = match axis {
        Some(u) => frame(ab, u, norm, dot)?.map(|e| (u, e)),
        None => None,
    };
    if let Some((u, e)) = linear {
        let da = dot(offset, e)?;
        // Subtraction between two Qt floats is evaluated by Python in f64.
        let db = (f64::from(da) - f64::from(dot(ab, e)?)) as f32;
        let off = e.mul(da);
        return Ok((
            dot(ab, u)?.abs(),
            off,
            a.add(off),
            b.add(e.mul(db)),
            Some(e),
        ));
    }
    let length = norm(ab)?;
    let off = if f64::from(length) < 1e-9 {
        offset
    } else {
        let dir = ab.div(length);
        offset.sub(dir.mul(dot(offset, dir)?))
    };
    Ok((length, off, a.add(off), b.add(off), None))
}

type Site = (f32, f32, f32);
type Row = (Site, Site, Site, Option<Site>);
type Layout = (f32, Site, Site, Site, Option<Site>);
fn vector(p: Site) -> V {
    V(p.0, p.1, p.2)
}
fn xyz(p: V) -> Site {
    (p.0, p.1, p.2)
}

fn project(
    rows: &[Row],
    norm: impl Fn(V) -> PyResult<f32>,
    dot: impl Fn(V, V) -> PyResult<f32>,
) -> PyResult<Vec<Layout>> {
    rows.iter()
        .map(|&(a, b, o, u)| {
            let (value, off, start, end, e) =
                project_row(vector(a), vector(b), vector(o), u.map(vector), &norm, &dot)?;
            Ok((value, xyz(off), xyz(start), xyz(end), e.map(xyz)))
        })
        .collect()
}

/// Qt owns the platform-specific arithmetic until its length formula is known.
#[pyfunction(signature=(rows,hypot=None,*,qt_vector=None))]
pub(crate) fn dimension_rows(
    py: Python<'_>,
    rows: Vec<Row>,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<Layout>> {
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| project(&rows, |v| Ok(length(v, h)), |a, b| Ok(a.dot(b, h))));
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("expected Qt vector arithmetic"))?;
    let point = |v: V| ty.call1(xyz(v));
    let dot = ty.getattr("dotProduct")?;
    project(
        &rows,
        |v| point(v)?.call_method0("length")?.extract(),
        |a, b| dot.call1((point(a)?, point(b)?))?.extract(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extent_and_square_extensions() {
        let h = crate::facegeom::Hypot::Msvc;
        let origin = V(0., 0., 0.);
        let axis = V(1., 0., 0.);
        let layout = |b| {
            project_row(
                origin,
                b,
                V(1., 2., 3.),
                Some(axis),
                &|v| Ok::<_, ()>(length(v, h)),
                &|a, b| Ok(a.dot(b, h)),
            )
            .unwrap()
        };
        let (value, off, p, q, e) = layout(V(-3., 4., 0.));
        assert_eq!(value, 3.);
        assert_eq!(xyz(off), (0., 2., 0.));
        assert_eq!(xyz(p), (0., 2., 0.));
        assert_eq!(xyz(q), (-3., 2., 0.));
        assert_eq!(e.map(xyz), Some((0., 1., 0.)));
        let (_, off, _, _, e) = layout(axis);
        assert!(e.is_none());
        assert_eq!(xyz(off), (0., 2., 3.));
        assert_eq!(xyz(layout(origin).1), (1., 2., 3.));
    }
}

// Page coordinates may be integers in a saved document. Python min/max
// retain the first value on a tie and a valid integral span is serialized
// differently from a float. Compare the original objects in point order.
fn paper_interval<'py>(
    base: &Bound<'py, PyAny>,
    zero: &Bound<'py, PyAny>,
    floor: &Bound<'py, PyAny>,
    values: [&Bound<'py, PyAny>; 3],
) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
    let mut low = zero;
    let mut high = zero;
    for v in values {
        if v.lt(low)? {
            low = v;
        }
        if v.gt(high)? {
            high = v;
        }
    }
    let origin = base.add(low)?;
    let width = high.sub(low)?;
    Ok((
        origin,
        if width.gt(floor)? {
            width
        } else {
            floor.clone()
        },
    ))
}

type PaperBox<'py> = (
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
    Bound<'py, PyAny>,
);

/// Bounds of the two measured points and the displayed dimension line.
/// Keep row order with label formatting so the first invalid item still
/// identifies the problem when a document has several malformed rows.
#[pyfunction]
pub(crate) fn sheet_dimension_bounds<'py>(
    py: Python<'py>,
    x: &Bound<'py, PyAny>,
    y: &Bound<'py, PyAny>,
    dx: &Bound<'py, PyAny>,
    dy: &Bound<'py, PyAny>,
    segment: &Bound<'py, PyAny>,
) -> PyResult<PaperBox<'py>> {
    let zero = 0i32.into_pyobject(py)?.into_any();
    let w = 3.0f64.into_pyobject(py)?.into_any();
    let h = 4.0f64.into_pyobject(py)?.into_any();
    let a = segment.get_item(0)?;
    let b = segment.get_item(1)?;
    let (left, width) = paper_interval(x, &zero, &w, [dx, &a.get_item(0)?, &b.get_item(0)?])?;
    let (top, height) = paper_interval(y, &zero, &h, [dy, &a.get_item(1)?, &b.get_item(1)?])?;
    Ok((left, top, width, height))
}
