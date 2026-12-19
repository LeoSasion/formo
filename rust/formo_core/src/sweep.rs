// SPDX-License-Identifier: GPL-3.0-or-later
//! Follow Me. Station and loop order define both side topology and preview.
use crate::facegeom::{length, V3};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Point = [f32; 3];
fn vector([x, y, z]: Point) -> V3 {
    V3(x, y, z)
}

fn wall_rows(
    sizes: &[usize],
    width: usize,
    stations: usize,
    closed: bool,
    distance: impl Fn(usize, usize) -> PyResult<f64>,
) -> PyResult<Vec<Vec<usize>>> {
    let spans = if closed { stations } else { stations - 1 };
    let mut rows = Vec::with_capacity(spans * width);
    for step in 0..spans {
        let (mut a, mut b) = (step * width, (step + 1) % stations * width);
        for &n in sizes {
            for i in 0..n {
                let j = (i + 1) % n;
                // Collapse only adjacent duplicates, in the original order.
                // At a pole a quad becomes a triangle or disappears entirely.
                let mut ids = [a + i; 4];
                let mut len = 1;
                for next in [a + j, b + j, b + i] {
                    if distance(next, ids[len - 1])? >= 1e-9 {
                        ids[len] = next;
                        len += 1
                    }
                }
                if len > 1 && distance(ids[0], ids[len - 1])? < 1e-9 {
                    len -= 1
                }
                if len >= 3 {
                    rows.push(ids[..len].to_vec())
                }
            }
            a += n;
            b += n;
        }
    }
    Ok(rows)
}

#[pyfunction(signature=(points,sizes,closed,hypot=None,qt_length=None))]
pub(crate) fn sweep_wall_indices(
    py: Python<'_>,
    points: Vec<Point>,
    sizes: Vec<usize>,
    closed: bool,
    hypot: Option<&str>,
    qt_length: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<Vec<usize>>> {
    let distance = qt_length.map(|norm| move |i: usize, j: usize| norm.call1((i, j))?.extract());
    checked_wall_rows(py, &points, &sizes, closed, hypot, distance)
}

fn checked_wall_rows(
    py: Python<'_>,
    points: &[Point],
    sizes: &[usize],
    closed: bool,
    hypot: Option<&str>,
    qt_length: Option<impl Fn(usize, usize) -> PyResult<f64>>,
) -> PyResult<Vec<Vec<usize>>> {
    if points.is_empty() {
        return Ok(vec![]);
    }
    let width = sizes.iter().copied().fold(0usize, usize::saturating_add);
    if width == 0 || !points.len().is_multiple_of(width) {
        return Err(PyValueError::new_err("expected complete sweep stations"));
    }
    let stations = points.len() / width;
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        py.detach(|| {
            wall_rows(sizes, width, stations, closed, |i, j| {
                Ok(f64::from(length(
                    vector(points[i]).sub(vector(points[j])),
                    h,
                )))
            })
        })
    } else {
        let qt_length =
            qt_length.ok_or_else(|| PyValueError::new_err("expected a sweep length provider"))?;
        wall_rows(sizes, width, stations, closed, |i, j| {
            // Only the comparison with 1e-9 is observable. A finite
            // component alone can certify a clearly long edge. Keep Qt
            // for short distances, the threshold and non-finite data.
            let V3(x, y, z) = vector(points[i]).sub(vector(points[j]));
            if x.is_finite() && y.is_finite() && z.is_finite() {
                let bound = x.abs().max(y.abs()).max(z.abs());
                if bound > 2e-9 || bound == 0. {
                    return Ok(f64::from(bound));
                }
            }
            qt_length(i, j)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_shared_pole_makes_two_triangles() {
        let p = [0, 1, 2, 0, 3, 4];
        let rows = wall_rows(&[3], 3, 2, false, |i, j| {
            Ok(if p[i] == p[j] { 0. } else { 1. })
        })
        .unwrap();
        assert_eq!(rows, [vec![0, 1, 4], vec![1, 2, 5, 4], vec![2, 0, 5]]);
    }
}

type Plane = [Point; 3];
type Stations = Vec<Vec<(f32, f32, f32)>>;

fn project_steps(
    points: Vec<Point>,
    planes: Vec<Plane>,
    dot: impl Fn(V3, V3) -> PyResult<f64>,
) -> PyResult<Option<Stations>> {
    let mut ring: Vec<_> = points.into_iter().map(vector).collect();
    let mut out = Vec::with_capacity(planes.len());
    for [d, o, n] in planes {
        let (direction, origin, normal) = (vector(d), vector(o), vector(n));
        let den = dot(direction, normal)?;
        if den.abs() < 1e-9 {
            return Ok(None);
        }
        let mut step = Vec::with_capacity(ring.len());
        for p in &mut ring {
            // PySide divides as Python floats and converts the scale back
            // to a float32 before multiplying the QVector3D.
            let t = (dot(origin.sub(*p), normal)? / den) as f32;
            *p = p.add(direction.mul(t));
            step.push((p.0, p.1, p.2))
        }
        out.push(step)
    }
    Ok(Some(out))
}

#[pyfunction(signature=(points,planes,hypot=None,qt_dot=None))]
pub(crate) fn sweep_project(
    py: Python<'_>,
    points: Vec<Point>,
    planes: Vec<Plane>,
    hypot: Option<&str>,
    qt_dot: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<Stations>> {
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        py.detach(move || project_steps(points, planes, |a, b| Ok(f64::from(a.dot(b, h)))))
    } else {
        let dot = qt_dot.ok_or_else(|| PyValueError::new_err("expected a sweep dot product"))?;
        project_steps(points, planes, |a, b| {
            dot.call1(((a.0, a.1, a.2), (b.0, b.1, b.2)))?.extract()
        })
    }
}

/// Share the same coordinate tuples between adjacent preview walls. No
/// temporary Python integer per corner is needed on this read-only path.
#[pyfunction(signature=(points,sizes,closed,hypot=None,qt_length=None))]
pub(crate) fn sweep_preview_walls<'py>(
    py: Python<'py>,
    points: &Bound<'py, pyo3::types::PyList>,
    sizes: Vec<usize>,
    closed: bool,
    hypot: Option<&str>,
    qt_length: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    use pyo3::types::PyList;
    let rows = sweep_wall_indices(py, points.extract()?, sizes, closed, hypot, qt_length)?;
    let out = PyList::empty(py);
    for ids in rows {
        let wall = PyList::empty(py);
        for i in ids {
            wall.append(points.get_item(i)?)?;
        }
        out.append(wall)?;
    }
    Ok(out)
}

type Loops<'py> = Bound<'py, pyo3::types::PyList>;

/// Keep projected stations in Rust while identifying the walls. Emit
/// each point once, with the terminal loops following the side faces.
#[pyfunction(signature=(points,planes,sizes,closed,hypot=None,qt_dot=None,qt_length=None))]
pub(crate) fn sweep_project_preview<'py>(
    py: Python<'py>,
    points: Vec<Point>,
    planes: Vec<Plane>,
    sizes: Vec<usize>,
    closed: bool,
    hypot: Option<&str>,
    qt_dot: Option<&Bound<'py, PyAny>>,
    qt_length: Option<&Bound<'py, PyAny>>,
) -> PyResult<Loops<'py>> {
    let n = points.len();
    if sizes.iter().try_fold(0usize, |a, &b| a.checked_add(b)) != Some(n) {
        return Err(PyValueError::new_err("expected complete sweep loops"));
    }
    let Some(stations) = sweep_project(py, points, planes, hypot, qt_dot)? else {
        return Ok(pyo3::types::PyList::empty(py));
    };
    if stations.is_empty() {
        return Ok(pyo3::types::PyList::empty(py));
    }
    let raw: Vec<_> = stations
        .into_iter()
        .flatten()
        .map(|(x, y, z)| [x, y, z])
        .collect();
    let tuple = |i: usize| {
        let [x, y, z] = raw[i];
        (x, y, z)
    };
    let distance = qt_length.map(|norm| move |i, j| norm.call1((tuple(i), tuple(j)))?.extract());
    let mut walls = checked_wall_rows(py, &raw, &sizes, closed, hypot, distance)?;
    if !closed {
        let mut start = raw.len() - n;
        for size in sizes {
            walls.push((start..start + size).collect());
            start += size;
        }
    }
    let refs = (0..raw.len())
        .map(|i| tuple(i).into_pyobject(py))
        .collect::<PyResult<Vec<_>>>()?;
    use pyo3::types::PyList;
    let mut out = Vec::with_capacity(walls.len());
    for ids in walls {
        out.push(PyList::new(py, ids.into_iter().map(|i| &refs[i]))?);
    }
    PyList::new(py, out)
}
