// SPDX-License-Identifier: GPL-3.0-or-later
//! Compact JSON for the two internal workbench drawing arrays.

use std::collections::HashMap;
use std::hash::Hash;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

const CACHE_LIMIT: usize = 4096;

fn cached<K: Eq + Hash>(
    output: &mut Vec<u8>,
    cache: &mut HashMap<K, String>,
    key: K,
    spell: impl FnOnce() -> PyResult<String>,
) -> PyResult<()> {
    if let Some(text) = cache.get(&key) {
        output.extend_from_slice(text.as_bytes());
    } else {
        let text = spell()?;
        output.extend_from_slice(text.as_bytes());
        if cache.len() < CACHE_LIMIT {
            cache.insert(key, text);
        }
    }
    Ok(())
}

struct GeometryJson<'a, 'py> {
    bytes: Vec<u8>,
    numbers: HashMap<u64, String>,
    strings: HashMap<usize, String>,
    integers: HashMap<usize, String>,
    quote: &'a Bound<'py, PyAny>,
    standard: &'a Bound<'py, PyAny>,
}

impl<'py> GeometryJson<'_, 'py> {
    fn string(&mut self, value: &Bound<'py, PyString>) -> PyResult<()> {
        // The snapshot retains these immutable strings throughout encoding.
        cached(
            &mut self.bytes,
            &mut self.strings,
            value.as_ptr() as usize,
            || {
                let text = self.quote.call1((value,))?.cast_into::<PyString>()?;
                Ok(text.to_str()?.to_owned())
            },
        )
    }

    fn standard_value(&mut self, value: &Bound<'py, PyAny>) -> PyResult<()> {
        let encoded = self.standard.call1((value,))?.cast_into::<PyString>()?;
        self.bytes.extend_from_slice(encoded.to_str()?.as_bytes());
        Ok(())
    }

    fn value(&mut self, value: &Bound<'py, PyAny>, depth: usize) -> PyResult<()> {
        if depth > 32 {
            return Err(PyValueError::new_err(
                "Unexpected nesting in workbench geometry",
            ));
        }
        if value.is_none() {
            self.bytes.extend_from_slice(b"null");
        } else if let Ok(value) = value.cast_exact::<PyBool>() {
            self.bytes
                .extend_from_slice(if value.is_true() { b"true" } else { b"false" });
        } else if let Ok(number) = value.cast_exact::<PyFloat>() {
            let f = number.value();
            if !f.is_finite() {
                return self.standard_value(value);
            }
            // The complete bit pattern distinguishes signed zero. The spelling is
            // exactly the one Python uses for its own JSON numbers.
            cached(&mut self.bytes, &mut self.numbers, f.to_bits(), || {
                Ok(number.repr()?.to_str()?.to_owned())
            })?;
        } else if let Ok(value) = value.cast_exact::<PyInt>() {
            cached(
                &mut self.bytes,
                &mut self.integers,
                value.as_ptr() as usize,
                || Ok(value.repr()?.to_str()?.to_owned()),
            )?;
        } else if let Ok(value) = value.cast::<PyString>() {
            self.string(value)?;
        } else if let Ok(items) = value.cast_exact::<PyList>() {
            self.array(items.iter(), depth)?;
        } else if let Ok(items) = value.cast_exact::<PyTuple>() {
            self.array(items.iter(), depth)?;
        } else if let Ok(fields) = value.cast_exact::<PyDict>() {
            self.bytes.push(b'{');
            for (i, (key, value)) in fields.iter().enumerate() {
                if i != 0 {
                    self.bytes.push(b',');
                }
                // These wire dictionaries have string literal keys.
                self.string(key.cast::<PyString>()?)?;
                self.bytes.push(b':');
                self.value(&value, depth + 1)?;
            }
            self.bytes.push(b'}');
        } else {
            // Keep stdlib spellings and error handling for exceptional values,
            // including Python number subclasses.
            self.standard_value(value)?;
        }
        Ok(())
    }

    fn array(
        &mut self,
        values: impl Iterator<Item = Bound<'py, PyAny>>,
        depth: usize,
    ) -> PyResult<()> {
        self.bytes.push(b'[');
        for (i, value) in values.enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            self.value(&value, depth + 1)?;
        }
        self.bytes.push(b']');
        Ok(())
    }
}

#[pyfunction]
pub(crate) fn workbench_geometry_json<'py>(
    py: Python<'py>,
    triangles: &Bound<'py, PyList>,
    edges: &Bound<'py, PyList>,
    quote: &Bound<'py, PyAny>,
    standard: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
    let mut encoder = GeometryJson {
        bytes: Vec::new(),
        numbers: HashMap::new(),
        strings: HashMap::new(),
        integers: HashMap::new(),
        quote,
        standard,
    };
    encoder.array(triangles.iter(), 0)?;
    let triangles = PyBytes::new(py, &encoder.bytes);
    encoder.bytes.clear();
    encoder.array(edges.iter(), 0)?;
    Ok((triangles, PyBytes::new(py, &encoder.bytes)))
}
