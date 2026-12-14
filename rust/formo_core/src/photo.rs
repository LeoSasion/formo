// SPDX-License-Identifier: GPL-3.0-or-later
//! Fixed photo orientation and translation along the origin's ray.
use crate::hlr_merge::{cross, dot};
use pyo3::{
    exceptions::PyValueError,
    prelude::*,
    types::{PyFloat, PyFloatMethods},
};

type Ray = [f64; 3];

struct Axes {
    right: Ray,
    up: Ray,
    back: Ray,
    flipped: bool,
}

fn unit(p: Ray) -> Option<Ray> {
    let n = dot(p, p).sqrt();
    if n < 1e-15 || !n.is_finite() {
        return None;
    }
    Some(p.map(|v| v / n))
}

/// Image directions are columns of the rotation. The camera axes in
/// world space are its rows. Keep X fixed when a lens has been supplied.
fn axes(vx: (f64, f64), vy: (f64, f64), f: f64) -> Result<Axes, &'static str> {
    let x = unit([vx.0, vx.1, -f]).ok_or("focal")?;
    let mut y = unit([vy.0, vy.1, -f]).ok_or("focal")?;
    let d = dot(x, y);
    y = unit(std::array::from_fn(|k| y[k] - x[k] * d)).ok_or("same_point")?;
    let mut z = cross(x, y);
    let flipped = z[1] < 0.;
    if flipped {
        y = y.map(|v| -v);
        z = z.map(|v| -v);
    }
    let row = |i| [x[i], y[i], z[i]];
    Ok(Axes {
        right: row(0),
        up: row(1),
        back: row(2),
        flipped,
    })
}

struct Scale {
    origin: Ray,
    product: f64,
    squared: f64,
}

/// The origin and scale handle lie on two image rays. Reject coincident
/// handles before converting the user-provided scale length.
fn scale_info(origin: Ray, handle: Ray, z: Ray) -> Option<Scale> {
    let a = cross(origin, handle);
    let b = cross(z, handle);
    let squared = dot(a, a);
    if squared < 1e-18 {
        return None;
    }
    Some(Scale {
        origin,
        product: dot(b, a),
        squared,
    })
}

fn camera_eye(scale: Scale, ax: &Axes, length: f64) -> Option<Ray> {
    let s = -length * scale.product / scale.squared;
    if s <= 0. || !s.is_finite() {
        return None;
    }
    let o = scale.origin.map(|v| v * s);
    Some(std::array::from_fn(|i| {
        -(o[0] * ax.right[i] + o[1] * ax.up[i] + o[2] * ax.back[i])
    }))
}

#[pyclass(frozen, module = "formo_core")]
pub(crate) struct PhotoFrame {
    axes: Axes,
    focal: f64,
}

#[pyfunction]
pub(crate) fn photo_frame(vx: (f64, f64), vy: (f64, f64), focal: f64) -> PyResult<PhotoFrame> {
    let axes = axes(vx, vy, focal).map_err(PyValueError::new_err)?;
    Ok(PhotoFrame { axes, focal })
}

type Point = (f64, f64, f64);
type Placement = (Point, Point, Point, Option<Point>, bool);
type SolutionRow = (Option<[f64; 12]>, bool);
#[pymethods]
impl PhotoFrame {
    /// A missing placement means coincident handles. A missing eye means
    /// that the handle would place the object behind the camera.
    fn place(
        &self,
        origin: (f64, f64),
        handle: (f64, f64),
        photo: &Bound<'_, PyAny>,
    ) -> PyResult<Option<Placement>> {
        let ax = &self.axes;
        let z = [ax.right[2], ax.up[2], ax.back[2]];
        let Some(scale) = scale_info(
            [origin.0, origin.1, -self.focal],
            [handle.0, handle.1, -self.focal],
            z,
        ) else {
            return Ok(None);
        };
        let length = photo.getattr("scale_length")?;
        // float(...) accepts strings and custom conversion protocols. It
        // must run only after the handle separation check.
        let metres = if let Ok(value) = length.cast_exact::<PyFloat>() {
            value.value()
        } else {
            photo
                .py()
                .get_type::<PyFloat>()
                .call1((length,))?
                .extract::<f64>()?
        };
        let eye = camera_eye(scale, ax, metres).map(Into::into);
        Ok(Some((
            ax.right.into(),
            ax.up.into(),
            ax.back.into(),
            eye,
            ax.flipped,
        )))
    }

    /// One scalar row for a retained solution. The public place() tuple
    /// and the packed adapter share all length conversion and scale checks.
    fn place_coordinates(
        &self,
        origin: (f64, f64),
        handle: (f64, f64),
        photo: &Bound<'_, PyAny>,
    ) -> PyResult<Option<SolutionRow>> {
        let Some((r, u, b, eye, flipped)) = self.place(origin, handle, photo)? else {
            return Ok(None);
        };
        let coordinates = eye.map(|e| [r.0, r.1, r.2, u.0, u.1, u.2, b.0, b.1, b.2, e.0, e.1, e.2]);
        Ok(Some((coordinates, flipped)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_use_the_length_after_checking_the_handles() {
        let ax = axes((2., 0.), (-2., 0.), 2.).unwrap();
        let z = [ax.right[2], ax.up[2], ax.back[2]];
        let origin = [0., -0.5, -2.];
        assert!(scale_info(origin, origin, z).is_none());
        let at = |s| camera_eye(scale_info(origin, [0., 0., -2.], z).unwrap(), &ax, s);
        let eye = at(2.).unwrap();
        assert_eq!(at(4.), Some(eye.map(|v| v * 2.)));
        assert!(at(-2.).is_none());
        assert!(at(f64::INFINITY).is_none());
    }

    #[test]
    fn reject_unusable_or_collinear_rays() {
        assert_eq!(axes((0., 0.), (1., 1.), 0.).err(), Some("focal"));
        assert_eq!(axes((1., 0.), (1., 0.), 0.).err(), Some("same_point"));
        for sign in [1., -1.] {
            let frame = axes((sign, 0.), (-sign, 0.), 1.).unwrap();
            assert!(frame.up[2] >= 0.);
            assert_eq!(frame.flipped, sign < 0.);
        }
    }
}
