// SPDX-License-Identifier: GPL-3.0-or-later
//! Finite camera timeline and interpolation shared with live orbit sampling.
use pyo3::{
    exceptions::{PyOverflowError, PyValueError},
    intern,
    prelude::*,
    types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple},
};

type Step = (i64, i64, f64);

/// Python floors a quotient reconstructed from the remainder. For example
/// 1.0 // 0.1 is nine even though 1.0 / 0.1 rounds to ten.
fn legs(t: f64, length: f64) -> PyResult<f64> {
    let quotient = (t - (t % length)) / length;
    if quotient.is_nan() {
        return Err(PyValueError::new_err("cannot convert float NaN to integer"));
    }
    if quotient.is_infinite() {
        return Err(PyOverflowError::new_err(
            "cannot convert float infinity to integer",
        ));
    }
    let floor = quotient.floor();
    Ok(if quotient - floor > 0.5 {
        floor + 1.
    } else {
        floor
    })
}

/// A finite video starts at the first saved pose and holds its lens
/// until arrival at the next. Its last pose is requested exactly once.
fn frame_step(
    i: usize,
    count: usize,
    n: i64,
    transition: f64,
    pause: f64,
    fps: i64,
) -> PyResult<Step> {
    if i == count - 1 {
        return Ok((if i == 0 { 0 } else { n - 1 }, -1, 0.));
    }
    let t = i as f64 / fps as f64;
    if n == 1 || t < pause {
        return Ok((0, -1, 0.));
    }
    // The workbench visits a finite list starting at pose zero.
    // run.at() also supports unbounded live clocks and looping.
    let duration = transition.max(0.);
    let length = duration + pause;
    if length <= 0. {
        return Ok((1, -1, 0.));
    }
    let t = t - pause;
    let k = legs(t, length)?;
    if k as i64 >= n - 1 {
        return Ok((n - 1, -1, 0.));
    }
    let elapsed = t - k * length;
    if elapsed >= duration {
        return Ok((k as i64 + 1, -1, 0.));
    }
    Ok((k as i64, k as i64 + 1, elapsed))
}

// Exact scalar operations shared between camera frames.
use std::f64::consts::{PI, TAU};

#[pyfunction]
pub(crate) fn camera_ease(angle: f64) -> f64 {
    0.5 - 0.5 * crate::cos(angle)
}

#[pyfunction]
pub(crate) fn camera_turn(delta: f64) -> PyResult<f64> {
    if delta.is_infinite() {
        return Err(PyValueError::new_err("math domain error"));
    }
    let d = delta % TAU;
    Ok(if d > PI {
        d - TAU
    } else if d <= -PI {
        d + TAU
    } else {
        d
    })
}

fn glide_weight(transition: f64, elapsed: f64) -> f64 {
    if transition <= 0. || elapsed >= transition {
        return 1.;
    }
    let u = elapsed / transition;
    camera_ease(PI * if u.is_nan() { 1. } else { u.clamp(0., 1.) })
}

/// Only use native subtraction when two integer operands can be subtracted
/// exactly in binary64. Endpoints always keep their original Python values.
fn number(value: &Bound<'_, PyAny>) -> Option<f64> {
    if let Ok(f) = value.cast_exact::<PyFloat>() {
        let x = f.value();
        return x.is_finite().then_some(x);
    }
    let integer = value.cast_exact::<PyInt>().ok()?.extract::<i64>().ok()?;
    (integer.unsigned_abs() <= 1 << 52).then_some(integer as f64)
}

#[derive(Clone, Copy)]
struct Orbit {
    xyz: [f64; 3],
    distance: f64,
    yaw: f64,
    pitch: f64,
    fov: f64,
    perspective: bool,
    two_point: bool,
}

impl Orbit {
    fn read<'py>(fields: &Bound<'py, PyDict>) -> Option<Self> {
        let py = fields.py();
        let get = |key: &Bound<'py, PyString>| fields.get_item(key).ok().flatten();
        let coord = |key: &Bound<'py, PyString>| number(&get(key)?);
        let boolean = |key: &Bound<'py, PyString>| {
            get(key)?
                .cast_exact::<PyBool>()
                .ok()?
                .extract::<bool>()
                .ok()
        };
        let target = get(intern!(py, "target"))?;
        if !(target.is_exact_instance_of::<PyTuple>() || target.is_exact_instance_of::<PyList>())
            || target.len().ok()? != 3
        {
            return None;
        }
        let position = |i: usize| number(&target.get_item(i).ok()?);
        Some(Self {
            xyz: [position(0)?, position(1)?, position(2)?],
            distance: coord(intern!(py, "distance"))?,
            yaw: coord(intern!(py, "yaw"))?,
            pitch: coord(intern!(py, "pitch"))?,
            fov: coord(intern!(py, "fov_deg"))?,
            perspective: boolean(intern!(py, "perspective"))?,
            two_point: boolean(intern!(py, "two_point"))?,
        })
    }

    fn between(self, b: Self, u: f64) -> PyResult<Self> {
        let lerp = |x: f64, y: f64| x + (y - x) * u;
        let xyz = std::array::from_fn(|i| lerp(self.xyz[i], b.xyz[i]));
        let distance = |x: f64| crate::log(x.max(1e-9));
        let zoom = crate::exp(lerp(distance(self.distance), distance(b.distance)));
        if zoom.is_infinite() {
            return Err(PyOverflowError::new_err("math range error"));
        }
        Ok(Self {
            xyz,
            distance: zoom,
            yaw: self.yaw + camera_turn(b.yaw - self.yaw)? * u,
            pitch: lerp(self.pitch, b.pitch),
            fov: lerp(self.fov, b.fov),
            perspective: self.perspective || b.perspective,
            two_point: self.two_point && b.two_point,
        })
    }

    fn values(self, py: Python<'_>) -> PyResult<Bound<'_, PyTuple>> {
        let [x, y, z] = self.xyz;
        (
            (x, y, z),
            self.distance,
            self.yaw,
            self.pitch,
            self.fov,
            self.perspective,
            self.two_point,
        )
            .into_pyobject(py)
    }
}

/// Host arithmetic for variable-length targets, integers beyond exact
/// double precision, non-finite values and custom numeric protocols.
fn numeric_values<'py>(
    a: &Bound<'py, PyAny>,
    b: &Bound<'py, PyAny>,
    u: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    let py = a.py();
    let lerp = |x: &Bound<'py, PyAny>, y: &Bound<'py, PyAny>| x.add(y.sub(x)?.mul(u)?);
    let mut target = Vec::new();
    let left = a.getattr("target")?;
    let right = b.getattr("target")?;
    let first = left.try_iter()?;
    let mut second = right.try_iter()?;
    for x in first {
        let x = x?;
        let Some(y) = second.next() else { break };
        target.push(lerp(&x, &y?)?);
    }
    let target = PyTuple::new(py, target)?;
    let math = py.import("math")?;
    let positive = py.import("builtins")?.getattr("max")?;
    let da = positive.call1((a.getattr("distance")?, 1e-9))?;
    let db = positive.call1((b.getattr("distance")?, 1e-9))?;
    let log = math.getattr("log")?;
    let zoom = lerp(&log.call1((da,))?, &log.call1((db,))?)?;
    let distance = math.call_method1("exp", (zoom,))?;
    let initial = a.getattr("yaw")?;
    let start = a.getattr("yaw")?;
    let delta = b.getattr("yaw")?.sub(start)?;
    let yaw = initial.add(PyFloat::new(py, camera_turn(delta.extract()?)?).mul(u)?)?;
    let mut perspective = a.getattr("perspective")?;
    if !perspective.is_truthy()? {
        perspective = b.getattr("perspective")?;
    }
    let mut two = a.getattr("two_point")?;
    if two.is_truthy()? {
        two = b.getattr("two_point")?;
    }
    let pitch = lerp(&a.getattr("pitch")?, &b.getattr("pitch")?)?;
    let fov = lerp(&a.getattr("fov_deg")?, &b.getattr("fov_deg")?)?;
    (target, distance, yaw, pitch, fov, perspective, two).into_pyobject(py)
}

#[pyfunction]
pub(crate) fn camera_values<'py>(
    a: &Bound<'py, PyAny>,
    b: &Bound<'py, PyAny>,
    u: &Bound<'py, PyAny>,
    pose: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyTuple>> {
    if a.get_type().is(pose) && b.get_type().is(pose) {
        if let Some(u) = number(u) {
            let left = a.getattr("__dict__")?;
            let right = b.getattr("__dict__")?;
            if let (Some(start), Some(stop)) =
                (Orbit::read(left.cast()?), Orbit::read(right.cast()?))
            {
                return start.between(stop, u)?.values(a.py());
            }
        }
    }
    numeric_values(a, b, u)
}

struct Keyframe<'py> {
    camera: Bound<'py, PyDict>,
    pose: Bound<'py, PyAny>,
    state: Option<Bound<'py, PyDict>>,
    numeric: Option<Orbit>,
}

/// The camera supplies the lens and original key order. A glide reveals its
/// destination scene only on arrival. A single jump has a different rule:
/// it keeps the client's lens at t=0 even if the glide takes no time.
#[pyfunction]
#[allow(clippy::too_many_arguments)]
pub(crate) fn camera_frames<'py>(
    poses: &Bound<'py, PyList>,
    cameras: &Bound<'py, PyList>,
    views: &Bound<'py, PyAny>,
    ids: &Bound<'py, PyAny>,
    transition: f64,
    pause: f64,
    fps: i64,
    count: usize,
    plain_pose: &Bound<'py, PyAny>,
    pose_type: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyList>> {
    let py = poses.py();
    let keys = [
        intern!(py, "target"),
        intern!(py, "distance"),
        intern!(py, "yaw"),
        intern!(py, "pitch"),
        intern!(py, "fov_deg"),
        intern!(py, "perspective"),
        intern!(py, "two_point"),
    ];
    let n = poses.len();
    let direct = views.is_none();
    if n == 0
        || cameras.len() != n
        || fps <= 0
        || count == 0
        || count > 36_000
        || (direct && n != 2)
        || (!direct && views.len()? != n)
    {
        return Err(PyValueError::new_err("invalid camera plan"));
    }
    // Only a single jump borrows the caller's mutable target list.
    // A custom option lookup can edit it between consecutive frames.
    let live_start = direct
        && !ids.cast_exact::<PyDict>().is_ok_and(|options| {
            options
                .iter()
                .all(|(key, _)| key.is_exact_instance_of::<pyo3::types::PyString>())
        });
    let mut frames = Vec::with_capacity(n);
    for (pose, camera) in poses.iter().zip(cameras.iter()) {
        let camera = camera.cast_into_exact::<PyDict>()?;
        // Do not touch a custom __dict__ before the view lookup, or
        // inspect an unused pose in a one-frame plan.
        let state = if count > 1 && pose.get_type().is(plain_pose) {
            Some(
                pose.getattr(intern!(py, "__dict__"))?
                    .cast_into_exact::<PyDict>()?,
            )
        } else {
            None
        };
        let numeric = if live_start || count < 3 || transition <= 0. {
            None
        } else {
            state.as_ref().and_then(Orbit::read)
        };
        frames.push(Keyframe {
            camera,
            pose,
            state,
            numeric,
        });
    }
    // The workbench builds an ordinary list. Avoid boxing the same owner
    // number for every sampled frame without caching a live ID or view.
    let view_rows = views.cast_exact::<PyList>().ok();
    let result = PyList::empty(py);
    for i in 0..count {
        let (owner, from, dest, elapsed) = if direct {
            let t = if i + 1 < count {
                i as f64 / fps as f64
            } else {
                transition
            };
            (usize::from(t != 0.), 0, 1, t)
        } else {
            let (from, to, t) = frame_step(i, count, n as i64, transition, pause, fps)?;
            (from as usize, from as usize, to, t)
        };
        let a = &frames[from];
        let mut stop = a;
        let mut live_pose = None;
        let mut interpolated = None;
        if dest >= 0 {
            let b = &frames[dest as usize];
            let u = glide_weight(transition, elapsed);
            if u >= 1. {
                stop = b;
            } else if u > 0. {
                if let (Some(x), Some(y)) = (a.numeric, b.numeric) {
                    interpolated = Some(x.between(y, u)?);
                } else {
                    let values = numeric_values(&a.pose, &b.pose, PyFloat::new(py, u).as_any())?;
                    live_pose = Some(pose_type.call1(values)?);
                }
            }
        }
        // Preserve a custom lookup's timing and errors, including a view
        // skipped by all the samples that precede the exact final frame.
        let id = if direct {
            ids.get_item(intern!(py, "view"))?
        } else {
            let table = ids.getattr(intern!(py, "view_ids"))?;
            let view = match view_rows {
                Some(rows) => rows.get_item(owner)?,
                None => views.get_item(owner)?,
            };
            table.get_item(view)?
        };
        let camera = frames[owner].camera.copy()?;
        if let Some(orbit) = interpolated {
            let [x, y, z] = orbit.xyz;
            camera.set_item(keys[0], (x, y, z))?;
            camera.set_item(keys[1], orbit.distance)?;
            camera.set_item(keys[2], orbit.yaw)?;
            camera.set_item(keys[3], orbit.pitch)?;
            camera.set_item(keys[4], orbit.fov)?;
            camera.set_item(keys[5], orbit.perspective)?;
            camera.set_item(keys[6], orbit.two_point)?;
        } else if let (None, Some(state)) = (&live_pose, &stop.state) {
            camera.update(state.as_mapping())?;
            if let Some(target) = state.get_item(keys[0])? {
                if target.is_instance_of::<PyList>() {
                    camera.set_item(keys[0], target.call_method0("copy")?)?;
                }
            }
        } else {
            // vars(pose) and a list-valued target can each have a live
            // reader. Preserve the second read made by target.copy().
            let pose = live_pose.as_ref().unwrap_or(&stop.pose);
            let state = py.import("builtins")?.call_method1("vars", (pose,))?;
            camera.update(state.cast::<pyo3::types::PyMapping>()?)?;
            if pose.getattr(keys[0])?.is_instance_of::<PyList>() {
                camera.set_item(keys[0], pose.getattr(keys[0])?.call_method0("copy")?)?;
            }
        }
        let frame = PyDict::new(py);
        frame.set_item(intern!(py, "camera"), camera)?;
        frame.set_item(intern!(py, "view"), id)?;
        result.append(frame)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fraction_and_arrival() -> PyResult<()> {
        assert_eq!(legs(1., 0.1)?, 9.);
        assert_eq!(frame_step(60, 100, 15, 0.1, 0., 60)?.0, 9);
        assert_eq!(frame_step(4, 10, 3, 0., 1., 2)?, (2, -1, 0.));
        Ok(())
    }

    #[test]
    fn endpoints() -> PyResult<()> {
        assert_eq!(frame_step(0, 1, 12, 0., 0., 30)?, (0, -1, 0.));
        assert_eq!(frame_step(3, 4, 12, 0., 0., 30)?, (11, -1, 0.));
        assert_eq!(frame_step(3, 6, 2, 2., 1., 30)?, (0, -1, 0.));
        Ok(())
    }
}
