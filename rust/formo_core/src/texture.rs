// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared planar texture mapping for SKP, modeling and the preview bake.
use crate::facegeom::V3;
use pyo3::prelude::*;

type Direction = (f64, f64, f64);
type Axes = (Direction, Direction);
pub(crate) const VERTICAL_TOLERANCE: f64 = 1e-3;

/// .skp projection in Python's binary64 precision, including on export.
fn world_axes([mut nx, mut ny, mut nz]: [f64; 3]) -> Axes {
    let len = crate::scalar_pow(nx * nx + ny * ny + nz * nz, 0.5);
    if len > 1e-30 {
        nx /= len;
        ny /= len;
        nz /= len;
    }
    let (mut xx, mut xy) = (-ny, nx);
    let lx = crate::scalar_pow(xx * xx + xy * xy, 0.5);
    if lx < VERTICAL_TOLERANCE {
        // On an underside, negate X only. This is the measured .skp convention.
        return ((if nz > 0. { 1. } else { -1. }, 0., 0.), (0., 1., 0.));
    }
    xx /= lx;
    xy /= lx;
    ((xx, xy, 0.), (-nz * xy, nz * xx, nx * xy - ny * xx))
}

/// The renderer works in QVector3D precision after the basis construction.
pub(crate) fn projected_axes(n: V3, turn: Option<(f32, f32)>) -> (V3, V3) {
    let ((x, y, z), (a, b, d)) = world_axes([n.0 as f64, n.1 as f64, n.2 as f64]);
    let u = V3(x as f32, y as f32, z as f32);
    let v = V3(a as f32, b as f32, d as f32);
    match turn {
        Some((c, s)) => (u.mul(c).add(v.mul(s)), v.mul(c).sub(u.mul(s))),
        None => (u, v),
    }
}

#[pyfunction]
pub(crate) fn texture_basis(nx: f64, ny: f64, nz: f64) -> Axes {
    world_axes([nx, ny, nz])
}

type Triplet = (f32, f32, f32);

/// The renderer and interchange both divide in binary32.
pub(crate) fn planar_map(n: V3, turn: Option<(f32, f32)>, sw: f32, sh: f32) -> (V3, V3) {
    let (u, v) = projected_axes(n, turn);
    (u.div(sw), v.div(sh))
}

#[pyfunction(signature=(normal,turn,sw=1.0,sh=1.0))]
pub(crate) fn texture_axes(
    normal: Triplet,
    turn: Option<(f32, f32)>,
    sw: f32,
    sh: f32,
) -> (Triplet, Triplet) {
    let (x, y, z) = normal;
    let (u, v) = planar_map(V3(x, y, z), turn, sw, sh);
    ((u.0, u.1, u.2), (v.0, v.1, v.2))
}

type UV = (f64, f64);
type Dots = (f32, f32);

#[inline]
fn offset((du, dv): Dots, cu: f64, cv: f64) -> UV {
    (f64::from(du) + cu, f64::from(dv) + cv)
}

#[inline]
pub(crate) fn sample(gu: V3, cu: f64, gv: V3, cv: f64, p: V3, h: crate::facegeom::Hypot) -> UV {
    offset((gu.dot(p, h), gv.dot(p, h)), cu, cv)
}

fn wire(values: [UV; 3]) -> Option<[UV; 3]> {
    let uv = values.map(|(u, v)| (u, 1. - v));
    uv.iter()
        .all(|(u, v)| u.is_finite() && v.is_finite())
        .then_some(uv)
}

/// Project in local coordinates. Only the wire, not the interchange basis,
/// inverts V. Omit an invalid triangle independently for each side.
#[pyfunction]
pub(crate) fn texture_triangle(
    points: [Triplet; 3],
    gu: Triplet,
    cu: f64,
    gv: Triplet,
    cv: f64,
    hypot: &str,
) -> PyResult<Option<[UV; 3]>> {
    let h = crate::hypot_of(hypot)?;
    let vec = |(x, y, z): Triplet| V3(x, y, z);
    let (u, v) = (vec(gu), vec(gv));
    Ok(wire(points.map(|p| sample(u, cu, v, cv, vec(p), h))))
}

/// On an uncalibrated platform only the f32 dots come from Qt.
#[pyfunction]
pub(crate) fn texture_triangle_dots(dots: [Dots; 3], cu: f64, cv: f64) -> Option<[UV; 3]> {
    wire(dots.map(|p| offset(p, cu, cv)))
}

/// Coordinates for OBJ/GLB use the unscaled projection axes. Qt rounds
/// each dot product to f32. Tile size division *after* that is binary64.
/// Imported affine maps instead multiply the stored doubles directly.
enum ExportMap {
    Planar(V3, V3, f64, f64, crate::facegeom::Hypot),
    Affine([f64; 8]),
}

impl ExportMap {
    fn sample(&self, p: V3) -> UV {
        match *self {
            Self::Planar(u, v, sw, sh, h) => {
                (f64::from(p.dot(u, h)) / sw, f64::from(p.dot(v, h)) / sh)
            }
            Self::Affine([a, b, c, d, e, f, g, h]) => {
                let (x, y, z) = (f64::from(p.0), f64::from(p.1), f64::from(p.2));
                (a * x + b * y + c * z + d, e * x + f * y + g * z + h)
            }
        }
    }
}

pub(crate) type PlanarTile = (Triplet, Option<(f32, f32)>, f64, f64, String);

/// One projection per side. An extension-owned corner is deliberately
/// left for the caller to consume in the original triangle order.
#[pyfunction(signature=(triangles, vector, *, planar=None, affine=None))]
pub(crate) fn texture_export_uvs(
    triangles: &Bound<'_, pyo3::types::PyList>,
    vector: &Bound<'_, pyo3::types::PyType>,
    planar: Option<PlanarTile>,
    affine: Option<[f64; 8]>,
) -> PyResult<Option<Vec<[UV; 3]>>> {
    project_triangles(triangles, vector, planar, affine, |_, uv| uv)
}

pub(crate) fn project_triangles<T: Copy + Default>(
    triangles: &Bound<'_, pyo3::types::PyList>,
    vector: &Bound<'_, pyo3::types::PyType>,
    planar: Option<PlanarTile>,
    affine: Option<[f64; 8]>,
    store: impl Fn([f32; 3], UV) -> T,
) -> PyResult<Option<Vec<[T; 3]>>> {
    use pyo3::types::{PyDict, PyTuple};
    let map = match (planar, affine) {
        (Some(((x, y, z), turn, sw, sh, kind)), None) => {
            let size = |x: f64| if x.abs() > 1e-9 { x } else { 1. };
            let (u, v) = projected_axes(V3(x, y, z), turn);
            ExportMap::Planar(u, v, size(sw), size(sh), crate::hypot_of(&kind)?)
        }
        (None, Some(coefficients)) => ExportMap::Affine(coefficients),
        _ => {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "expected a single texture map",
            ))
        }
    };
    let py = triangles.py();
    let mut result = Vec::with_capacity(triangles.len());
    for tri in triangles.iter() {
        let Ok(tri) = tri.cast_exact::<PyTuple>() else {
            return Ok(None);
        };
        if tri.len() != 3 {
            return Ok(None);
        }
        let mut row = [T::default(); 3];
        for (dest, point) in row.iter_mut().zip(tri.iter()) {
            if !point.get_type().is(vector)
                || !point
                    .getattr(pyo3::intern!(py, "__dict__"))?
                    .cast_exact::<PyDict>()?
                    .is_empty()
            {
                return Ok(None);
            }
            let (x, y, z): Triplet = point
                .call_method0(pyo3::intern!(py, "toTuple"))?
                .extract()?;
            *dest = store([x, y, z], map.sample(V3(x, y, z)));
        }
        result.push(row);
    }
    Ok(Some(result))
}

#[cfg(test)]
mod export_tests {
    use super::*;

    #[test]
    fn tile_scale_follows_the_dot_product() {
        let map = ExportMap::Planar(
            V3(1., 0., 0.),
            V3(0., 1., 0.),
            10.,
            -2.,
            crate::facegeom::Hypot::Msvc,
        );
        assert_eq!(map.sample(V3(3., 4., 5.)), (0.3, -2.));
        let x = 1. + f32::EPSILON;
        let y = 1. - f32::EPSILON;
        let map = ExportMap::Planar(
            V3(y, 1., 0.),
            V3(0., 1., 0.),
            1.,
            1.,
            crate::facegeom::Hypot::Msvc,
        );
        assert_eq!(map.sample(V3(x, -1., 0.)), (0., -1.));
    }

    #[test]
    fn affine_coefficients_stay_double() {
        let factor = 1. + f64::EPSILON;
        let map = ExportMap::Affine([factor, 0., 0., -1., 0., 1., 1., 0.]);
        assert_eq!(map.sample(V3(1., 2., 3.)), (f64::EPSILON, 5.));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_thresholds_and_downward_orientation() {
        assert_eq!(world_axes([0., 0., -1.]), ((-1., 0., 0.), (0., 1., 0.)));
        assert_eq!(world_axes([0.00099, 0., 1.]).0, (1., 0., 0.));
        assert_eq!(world_axes([0.00101, 0., 1.]).0, (-0., 1., 0.));
        let (u, v) = projected_axes(V3(0., 0., 1.), Some((0., 1.)));
        assert_eq!((u.1, v.0), (1., -1.));
    }
}

// L^-T times each gradient, then subtract its dot product with the
// translation. Python scalar types can overload multiplication, addition
// and conversion. Apply each operation and matrix lookup in source order.
fn fitted<T>(
    [gx, gy, gz, c]: &[T; 4],
    product: impl Fn(usize, &T) -> PyResult<T>,
    add: impl Fn(T, T) -> PyResult<T>,
    number: impl Fn(T) -> PyResult<T>,
    subtract: impl Fn(&T, T) -> PyResult<T>,
) -> PyResult<[T; 4]> {
    let axis = |i: usize| {
        let xy = add(product(i, gx)?, product(i + 3, gy)?)?;
        number(add(xy, product(i + 6, gz)?)?)
    };
    let (x, y, z) = (axis(0)?, axis(1)?, axis(2)?);
    let xy = add(product(9, &x)?, product(10, &y)?)?;
    let shift = add(xy, product(11, &z)?)?;
    let offset = number(subtract(c, shift)?)?;
    Ok([x, y, z, offset])
}

fn fitted_numbers(m: &[f64; 12], row: &[f64; 4]) -> PyResult<[f64; 4]> {
    fitted(
        row,
        |i, v| Ok(if i < 9 { m[i] * v } else { v * m[i] }),
        |x, y| Ok(x + y),
        Ok,
        |u, v| Ok(u - v),
    )
}

fn ordinary(x: f64) -> bool {
    // Three factors, two sums and a subtraction. Even after cancellation
    // these binary64 operands cannot trigger a NumPy range exception.
    x == 0. || (1e-60..=1e60).contains(&x.abs())
}

#[pyclass(frozen)]
pub(crate) struct UvTransform {
    matrix: [f64; 12],
    ordinary: bool,
}

#[pymethods]
impl UvTransform {
    #[new]
    fn new(matrix: [f64; 12]) -> Self {
        Self {
            ordinary: matrix.iter().copied().all(ordinary),
            matrix,
        }
    }

    /// None asks the caller for the original operands, including their
    /// scalar types. Never coerce user objects with __float__ here.
    fn numbers(&self, uvw: &Bound<'_, PyAny>) -> PyResult<Option<[f64; 8]>> {
        use pyo3::types::{PyFloat, PyInt, PyList, PyTuple};
        if !self.ordinary
            || !(uvw.is_exact_instance_of::<PyList>() || uvw.is_exact_instance_of::<PyTuple>())
            || uvw.len()? != 8
        {
            return Ok(None);
        }
        let mut rows = [[0.; 4]; 2];
        for (i, x) in rows.iter_mut().flatten().enumerate() {
            let obj = uvw.get_item(i)?;
            *x = if let Ok(v) = obj.cast_exact::<PyFloat>() {
                v.value()
            } else if obj.is_exact_instance_of::<PyInt>() {
                let Ok(integer) = obj.extract::<i32>() else {
                    return Ok(None);
                };
                f64::from(integer)
            } else {
                return Ok(None);
            };
            if !ordinary(*x) {
                return Ok(None);
            }
        }
        let [x, y, z, u] = fitted_numbers(&self.matrix, &rows[0])?;
        let [a, b, c, v] = fitted_numbers(&self.matrix, &rows[1])?;
        Ok(Some([x, y, z, u, a, b, c, v]))
    }

    #[staticmethod]
    fn scalar_row<'py>(
        py: Python<'py>,
        linear: &Bound<'py, PyAny>,
        translation: [Bound<'py, PyAny>; 3],
        row: [Bound<'py, PyAny>; 4],
    ) -> PyResult<[Bound<'py, PyAny>; 4]> {
        let float = py.get_type::<pyo3::types::PyFloat>();
        fitted(
            &row,
            |i, v| {
                if i < 9 {
                    linear.get_item((i / 3, i % 3))?.mul(v)
                } else {
                    v.mul(&translation[i - 9])
                }
            },
            |a, b| a.add(b),
            |v| float.call1((v,)),
            |a, b| a.sub(b),
        )
    }
}

#[cfg(test)]
mod fitted_tests {
    use super::*;
    #[test]
    fn gradients_use_columns_and_offsets_follow_both_gradients() -> PyResult<()> {
        let m = [2., 3., 1., 1., -5., 0., 1., 1., 1., 2., -1., 3.];
        assert_eq!(fitted_numbers(&m, &[1., 0., 0., 7.])?, [2., 3., 1., 3.]);
        assert_eq!(fitted_numbers(&m, &[0., 1., 0., 0.])?, [1., -5., 0., -7.]);
        Ok(())
    }
}

/// The second axis of the projected texture diamond. Norms and
/// final orientation still use the drawing camera's scalar operations.
#[pyfunction]
pub(crate) fn pin_transverse<'py>(
    py: Python<'py>,
    normal: [f64; 3],
    axis: [f64; 3],
) -> Bound<'py, numpy::PyArray1<f64>> {
    numpy::PyArray1::from_slice(py, &crate::hlr_merge::cross(normal, axis))
}

#[pyfunction]
pub(crate) fn pin_corners<'py>(
    py: Python<'py>,
    centre: [f64; 3],
    axis: [f64; 3],
    other: [f64; 3],
    radius: f64,
) -> Bound<'py, numpy::PyArray2<f64>> {
    use numpy::IntoPyArray;
    let points = [axis, other, axis.map(|v| -v), other.map(|v| -v)]
        .map(|d| std::array::from_fn::<_, 3, _>(|k| centre[k] + d[k] * radius));
    numpy::ndarray::arr2(&points).into_pyarray(py)
}

/// Project a visible prefix of the diamond. When a corner lies behind
/// the eye the remaining probes are skipped before the next radius.
#[pyfunction]
pub(crate) fn pin_texture(
    points: numpy::PyReadonlyArray2<'_, f64>,
    u: [f64; 4],
    v: [f64; 4],
) -> PyResult<Vec<UV>> {
    let xyz = points.as_array();
    if xyz.ncols() != 3 || xyz.nrows() > 4 {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "expected at most four pin coordinates",
        ));
    }
    let mut out = Vec::with_capacity(xyz.nrows());
    let normal = u.iter().chain(&v).copied().all(ordinary);
    for (i, p) in xyz.rows().into_iter().enumerate() {
        let row = [p[0], p[1], p[2]];
        let pair = if normal && row.iter().copied().all(ordinary) {
            let map = |[x, y, z, c]: [f64; 4]| x * row[0] + y * row[1] + z * row[2] + c;
            (map(u), map(v))
        } else {
            // Retain NumPy's warnings and floating-point error policy
            // for non-finite coefficients or extreme coordinates.
            let dot = |[x, y, z, c]: [f64; 4]| -> PyResult<f64> {
                let py = points.py();
                let term = |j: usize, a| {
                    pyo3::types::PyFloat::new(py, a)
                        .as_any()
                        .mul(points.get_item((i, j))?)
                };
                term(0, x)?
                    .add(term(1, y)?)?
                    .add(term(2, z)?)?
                    .add(c)?
                    .extract()
            };
            (dot(u)?, dot(v)?)
        };
        out.push(pair);
    }
    Ok(out)
}
