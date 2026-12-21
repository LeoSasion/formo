// SPDX-License-Identifier: GPL-3.0-or-later
//! Color conversion shared by document material rows and surface paints.
#[cfg(feature = "python")]
use pyo3::{
    prelude::*,
    types::{PyDict, PyFloat, PyList, PyTuple},
};

// Keep the operand order of max(0, min(1, channel)): NaN selects
// the upper limit. Integer endpoints have an exact byte representation.
fn level(value: f64) -> (u8, f64) {
    let bounded = if value < 1. {
        if value > 0. {
            value
        } else {
            0.
        }
    } else {
        1.
    };
    ((bounded * 255.).round_ties_even() as u8, bounded)
}

pub(crate) fn rgb8(channels: [f64; 3]) -> [u8; 3] {
    channels.map(|v| level(v).0)
}

pub(crate) fn normalized(rgb: [u8; 3]) -> [f64; 3] {
    rgb.map(|v| f64::from(v) / 255.)
}

#[cfg(feature = "python")]
enum Channel<'py> {
    Plain(u8, f64),
    // Preserve Python rounding and the original numeric type, e.g. float32.
    Other(Bound<'py, PyAny>),
}

#[cfg(feature = "python")]
impl<'py> Channel<'py> {
    fn new(x: Bound<'py, PyAny>) -> PyResult<Self> {
        if let Ok(number) = x.cast_exact::<PyFloat>() {
            let (byte, v) = level(number.value());
            Ok(Self::Plain(byte, v))
        } else if !x.lt(1)? {
            Ok(Self::Plain(255, 1.))
        } else if !x.gt(0)? {
            Ok(Self::Plain(0, 0.))
        } else {
            Ok(Self::Other(x))
        }
    }

    fn byte(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        match self {
            Self::Plain(b, _) => Ok(b.into_pyobject(py)?.into_any()),
            Self::Other(v) => {
                let product = 255u8.into_pyobject(py)?.mul(v)?;
                py.import("builtins")?.getattr("round")?.call1((product,))
            }
        }
    }

    fn original(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        match self {
            // The clamp returns integer constants at both endpoints.
            Self::Plain(_, x) if *x == 0. || *x == 1. => {
                Ok((*x as u8).into_pyobject(py)?.into_any())
            }
            Self::Plain(_, x) => Ok(PyFloat::new(py, *x).into_any()),
            Self::Other(x) => Ok(x.clone()),
        }
    }

    fn differs(&self, bytes: &Bound<'py, PyList>, index: usize) -> PyResult<bool> {
        match self {
            Self::Plain(b, x) => Ok(*x != f64::from(*b) / 255.),
            Self::Other(x) => x.ne(bytes.get_item(index)?.div(255)?),
        }
    }
}

/// Material chips only need the byte representation. Convert one value
/// at a time so a custom comparison/rounding failure stays in input order.
#[cfg(feature = "python")]
#[pyfunction]
pub(crate) fn swatch_bytes<'py>(values: &Bound<'py, PyTuple>) -> PyResult<Bound<'py, PyList>> {
    let py = values.py();
    let out = PyList::empty(py);
    for v in values.iter() {
        out.append(Channel::new(v)?.byte(py)?)?;
    }
    Ok(out)
}

/// Surface paints keep the precise channels if the byte conversion
/// would change even one component. The matte bake relies on that input.
#[cfg(feature = "python")]
#[pyfunction]
pub(crate) fn surface_paint<'py>(values: &Bound<'py, PyTuple>) -> PyResult<Bound<'py, PyDict>> {
    let py = values.py();
    let channels = values
        .iter()
        .map(Channel::new)
        .collect::<PyResult<Vec<_>>>()?;
    let bytes = PyList::empty(py);
    for c in &channels {
        bytes.append(c.byte(py)?)?;
    }
    let result = PyDict::new(py);
    result.set_item("color", &bytes)?;
    for (i, c) in channels.iter().enumerate() {
        if c.differs(&bytes, i)? {
            let raw = PyList::empty(py);
            for value in &channels {
                raw.append(value.original(py)?)?;
            }
            result.set_item("material_rgba", raw)?;
            break;
        }
    }
    Ok(result)
}

#[test]
fn workbench_byte_boundaries() {
    assert_eq!(level(-0.), (0, 0.));
    assert_eq!(level(f64::NAN), (255, 1.));
    for k in 0u8..=255 {
        assert_eq!(level(f64::from(k) / 255.).0, k);
    }
    for k in 0u8..255 {
        let middle = (f64::from(k) + 0.5) / 255.;
        assert_eq!(level(middle).0, k + k % 2);
    }
}
