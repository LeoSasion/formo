// SPDX-License-Identifier: GPL-3.0-or-later
//! Connectivity and winding of a triangular fillet patch. The calling
//! planner retains the exact boundary objects shared with the strips.
use crate::facegeom::{region_area, V3};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyInt;

type Site = [f32; 3];
type Patch = (Vec<[usize; 3]>, Vec<[usize; 2]>);

fn v([x, y, z]: Site) -> V3 {
    V3(x, y, z)
}

fn grid<E>(
    n: usize,
    points: &[Site],
    center: V3,
    sign: f64,
    dot: impl Fn(V3, V3) -> Result<f64, E>,
) -> Result<Patch, E> {
    let mut triangles = Vec::with_capacity(n * n);
    let mut seams = Vec::with_capacity(3 * n * (n + 1) / 2);
    let mut start = 0;
    let mut push = |mut tri: [usize; 3]| -> Result<(), E> {
        let sites = tri.map(|i| points[i]);
        let area = v(region_area(&sites));
        let c = sites
            .into_iter()
            .map(v)
            .fold(V3(0., 0., 0.), V3::add)
            .div(3.);
        if dot(area, c.sub(center))? * sign < 0. {
            tri.reverse();
        }
        triangles.push(tri);
        Ok(())
    };
    for i in 0..=n {
        let width = n + 1 - i;
        for j in 0..width {
            let a = start + j;
            if j + 1 < width {
                push([a, a + width, a + 1])?;
                if j + 2 < width {
                    push([a + width, a + width + 1, a + 1])?;
                }
                seams.extend([[a, a + width], [a, a + 1]]);
            }
            if i > 0 {
                seams.push([a, a - width]);
            }
        }
        start += width;
    }
    Ok((triangles, seams))
}

#[pyfunction(signature=(n,points,center,sign,hypot=None,*,qt_vector=None))]
pub(crate) fn bevel_patch(
    py: Python<'_>,
    n: &Bound<'_, PyInt>,
    points: Vec<Site>,
    center: Site,
    sign: f64,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Patch> {
    let invalid = || PyValueError::new_err("expected triangular grid and center");
    let side = i128::from(n.extract::<i64>().map_err(|_| invalid())?);
    if side < 0 || points.len() as i128 != (side + 1) * (side + 2) / 2 {
        return Err(invalid());
    }
    let n = side as usize;
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| {
            grid(n, &points, v(center), sign, |a, b| {
                Ok(f64::from(a.dot(b, h)))
            })
        });
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("expected Qt vector arithmetic"))?;
    let point = |v: V3| ty.call1((v.0, v.1, v.2));
    let dot = ty.getattr("dotProduct")?;
    grid(n, &points, v(center), sign, |a, b| {
        // Only the sign is observable for a unit winding flag. Keep Qt's
        // operation near cancellation, underflow and overflow, and when a
        // non-unit multiplier could change a rounded value to zero.
        if sign.abs() == 1.
            && ![a.0, a.1, a.2, b.0, b.1, b.2]
                .iter()
                .any(|x| x.is_subnormal())
        {
            let (value, error) = crate::facegeom::dot_with_error((a.0, a.1, a.2), (b.0, b.1, b.2));
            if value.abs() > error && value.abs() + error < f64::from(f32::MAX) {
                return Ok(value);
            }
        }
        dot.call1((point(a)?, point(b)?))?.extract()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hollow_corner_reverses_winding_only() {
        let points = [[0., 0., 1.], [0., 1., 1.], [1., 0., 1.]];
        let patch = |sign| {
            grid(1, &points, V3(0., 0., 0.), sign, |a, b| {
                Ok::<_, ()>(f64::from(a.dot(b, crate::facegeom::Hypot::Msvc)))
            })
            .unwrap()
        };
        let (t, s) = patch(1.);
        assert_eq!(t, [[0, 2, 1]]);
        assert_eq!(s, [[0, 2], [0, 1], [2, 1]]);
        assert_eq!(patch(-1.), (vec![[1, 2, 0]], s));
    }
}
