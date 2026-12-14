// SPDX-License-Identifier: GPL-3.0-or-later
//! Compact JSON for the workbench's ordered drawing arrays.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use crate::weld::CellHasher;

use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};

const CACHE_LIMIT: usize = 4096;

/// Gather ordered display rows from an indexed mesh. Keep the immutable
/// coordinate tuple shared by every use of a vertex within this reply.
#[pyfunction]
pub(crate) fn workbench_placement_points<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f64>,
    triangles: PyReadonlyArray2<'_, i64>,
    edges: PyReadonlyArray2<'_, i64>,
) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    if pos.shape()[1] != 3 || triangles.shape()[1] != 3 || edges.shape()[1] != 2 {
        return Err(PyValueError::new_err(
            "expected xyz positions, triangle triples and edge pairs",
        ));
    }
    if !pos.is_c_contiguous()
        || !triangles.is_c_contiguous()
        || !edges.is_c_contiguous()
        || !pos.is_aligned()
        || !triangles.is_aligned()
        || !edges.is_aligned()
    {
        return Err(PyValueError::new_err(
            "expected packed, aligned placement arrays",
        ));
    }
    let points = pos
        .as_slice()?
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, z]| (x, y, z).into_pyobject(py))
        .collect::<PyResult<Vec<_>>>()?;
    let point = |i: i64| {
        usize::try_from(i)
            .ok()
            .and_then(|n| points.get(n))
            .ok_or_else(|| PyValueError::new_err("invalid placement vertex"))
    };
    let faces = PyList::empty(py);
    for &[a, b, c] in triangles.as_slice()?.as_chunks::<3>().0 {
        faces.append(PyList::new(py, [point(a)?, point(b)?, point(c)?])?)?;
    }
    let lines = PyList::empty(py);
    for &[a, b] in edges.as_slice()?.as_chunks::<2>().0 {
        lines.append(PyList::new(py, [point(a)?, point(b)?])?)?;
    }
    Ok((faces, lines))
}

// The bounded caches only look up machine words, never iterate them.
type Cache<V> = HashMap<u64, V, BuildHasherDefault<CellHasher>>;

fn cached(
    output: &mut Vec<u8>,
    cache: &mut Cache<String>,
    key: u64,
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

/// Compact JSON arrays for a small IGZ plan without material or layer
/// records. Spelling each referenced point once preserves Python's float
/// bytes. The two members can be spliced into a streamed group separately.
#[pyclass]
pub(crate) struct IgzPlanEncoder {
    numbers: Cache<String>,
}

#[pymethods]
impl IgzPlanEncoder {
    #[new]
    fn new() -> Self {
        Self {
            numbers: Cache::default(),
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "borrow the seven packed plan arrays"
    )]
    fn members<'py>(
        &mut self,
        py: Python<'py>,
        pos: PyReadonlyArray2<'_, f64>,
        edges: PyReadonlyArray2<'_, i64>,
        soft: PyReadonlyArray1<'_, u8>,
        hidden: PyReadonlyArray1<'_, u8>,
        corners: PyReadonlyArray1<'_, i64>,
        sizes: PyReadonlyArray1<'_, i64>,
        counts: PyReadonlyArray1<'_, i64>,
    ) -> PyResult<(Bound<'py, PyBytes>, usize)> {
        let error = || PyValueError::new_err("invalid small mesh layout");
        if pos.shape()[1] != 3
            || edges.shape()[1] != 2
            || !pos.is_c_contiguous()
            || !edges.is_c_contiguous()
            || !pos.is_aligned()
            || !edges.is_aligned()
            || !corners.is_aligned()
            || !sizes.is_aligned()
            || !counts.is_aligned()
        {
            return Err(error());
        }
        let xyz = pos.as_slice()?.as_chunks::<3>().0;
        let ends = edges.as_slice()?;
        let pairs = ends.as_chunks::<2>().0;
        let (soft, hidden) = (soft.as_slice()?, hidden.as_slice()?);
        let (corners, sizes, counts) = (corners.as_slice()?, sizes.as_slice()?, counts.as_slice()?);
        let spans = |rows: &[i64], n| {
            rows.iter()
                .try_fold(0usize, |sum, &x| sum.checked_add(usize::try_from(x).ok()?))
                == Some(n)
        };
        if soft.len() != pairs.len()
            || hidden.len() != pairs.len()
            || counts.contains(&0)
            || !spans(counts, sizes.len())
            || !spans(sizes, corners.len())
            || ends
                .iter()
                .chain(corners)
                .any(|&i| i < 0 || i as usize >= xyz.len())
        {
            return Err(error());
        }

        // Values are keyed by IEEE bits, so -0.0 and 0.0 never share a spelling.
        let numbers = &mut self.numbers;
        // The first occurrence is already in the combined output. Reuse
        // its range in either member, including across the split point.
        let mut ranges = vec![None::<std::ops::Range<usize>>; xyz.len()];
        let mut point = |out: &mut Vec<u8>, id: i64| -> PyResult<()> {
            let key = id as usize;
            let range = &mut ranges[key];
            if let Some(span) = range {
                out.extend_from_within(span.clone());
            } else {
                let start = out.len();
                out.push(b'[');
                for (j, x) in xyz[key].into_iter().enumerate() {
                    if !x.is_finite() {
                        return Err(PyValueError::new_err("non-finite small mesh"));
                    }
                    if j != 0 {
                        out.push(b',');
                    }
                    cached(out, numbers, x.to_bits(), || {
                        Ok(PyFloat::new(py, x).repr()?.to_str()?.to_owned())
                    })?;
                }
                out.push(b']');
                *range = Some(start..out.len());
            }
            Ok(())
        };

        let estimate = 48 * pairs.len().min(1024) + 20 * corners.len().min(4096);
        let mut out = Vec::with_capacity(estimate);
        out.push(b'[');
        for (i, &[a, b]) in pairs.iter().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"a\":");
            point(&mut out, a)?;
            out.extend_from_slice(b",\"b\":");
            point(&mut out, b)?;
            if soft[i] != 0 {
                out.extend_from_slice(b",\"soft\":true");
            }
            if hidden[i] != 0 {
                out.extend_from_slice(b",\"hidden\":true");
            }
            out.push(b'}');
        }
        out.push(b']');
        // One allocation and one scratch write, still two JSON members.
        let split = out.len();

        out.push(b'[');
        let mut offset = 0;
        let mut sizes = sizes.iter();
        for (i, &count) in counts.iter().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"vertices\":");
            for ring in 0..count {
                if ring == 1 {
                    out.extend_from_slice(b",\"holes\":[");
                } else if ring > 1 {
                    out.push(b',');
                }
                let end = offset + *sizes.next().ok_or_else(error)? as usize;
                out.push(b'[');
                for (j, &id) in corners[offset..end].iter().enumerate() {
                    if j != 0 {
                        out.push(b',');
                    }
                    point(&mut out, id)?;
                }
                out.push(b']');
                offset = end;
            }
            if count > 1 {
                out.push(b']');
            }
            out.push(b'}');
        }
        out.push(b']');
        Ok((PyBytes::new(py, &out), split))
    }
}

struct GeometryJson<'a, 'py> {
    bytes: Vec<u8>,
    numbers: Cache<String>,
    strings: Cache<String>,
    integers: Cache<String>,
    points: Option<Cache<std::ops::Range<usize>>>,
    point_bytes: Vec<u8>,
    quote: &'a Bound<'py, PyAny>,
    standard: &'a Bound<'py, PyAny>,
}

impl<'py> GeometryJson<'_, 'py> {
    fn string(&mut self, value: &Bound<'py, PyString>) -> PyResult<()> {
        // The snapshot retains these immutable strings throughout encoding.
        cached(
            &mut self.bytes,
            &mut self.strings,
            value.as_ptr() as u64,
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
        } else if let Ok(number) = value.cast::<PyFloat>() {
            let f = number.value();
            if !f.is_finite() {
                return self.standard_value(value);
            }
            // The complete bit pattern distinguishes signed zero. The spelling is
            // exactly the one Python uses for its own JSON numbers.
            cached(&mut self.bytes, &mut self.numbers, f.to_bits(), || {
                // Group bounds may be numpy.float64. JSON uses the base
                // float spelling even when the subclass overrides repr.
                let repr = if value.is_exact_instance_of::<PyFloat>() {
                    number.repr()?
                } else {
                    PyFloat::new(value.py(), f).repr()?
                };
                Ok(repr.to_str()?.to_owned())
            })?;
        } else if let Ok(value) = value.cast_exact::<PyInt>() {
            cached(
                &mut self.bytes,
                &mut self.integers,
                value.as_ptr() as u64,
                || Ok(value.repr()?.to_str()?.to_owned()),
            )?;
        } else if let Ok(value) = value.cast::<PyString>() {
            self.string(value)?;
        } else if let Ok(items) = value.cast_exact::<PyList>() {
            self.array(items.iter(), depth)?;
        } else if let Ok(items) = value.cast_exact::<PyTuple>() {
            // The editable mesh shares the same immutable position tuple in
            // triangles, edges and outlines. All remain alive for this call.
            let key = items.as_ptr() as u64;
            if let Some(range) = self.points.as_ref().and_then(|cache| cache.get(&key)) {
                self.bytes
                    .extend_from_slice(&self.point_bytes[range.clone()]);
            } else {
                let start = self.bytes.len();
                self.array(items.iter(), depth)?;
                if let Some(cache) = &mut self.points {
                    if cache.len() < CACHE_LIMIT
                        && items.len() == 3
                        && items.iter().all(|v| v.cast_exact::<PyFloat>().is_ok())
                    {
                        let offset = self.point_bytes.len();
                        self.point_bytes.extend_from_slice(&self.bytes[start..]);
                        cache.insert(key, offset..self.point_bytes.len());
                    }
                }
            }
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

#[pyfunction(signature = (triangles, edges, quote, standard, *, outlines=None, objects=None))]
pub(crate) fn workbench_geometry_json<'py>(
    py: Python<'py>,
    triangles: &Bound<'py, PyList>,
    edges: &Bound<'py, PyList>,
    quote: &Bound<'py, PyAny>,
    standard: &Bound<'py, PyAny>,
    outlines: Option<&Bound<'py, PyList>>,
    objects: Option<&Bound<'py, PyList>>,
) -> PyResult<Bound<'py, PyTuple>> {
    let mut encoder = GeometryJson {
        bytes: Vec::new(),
        numbers: Cache::default(),
        strings: Cache::default(),
        integers: Cache::default(),
        points: outlines
            .filter(|rows| !rows.is_empty())
            .map(|_| Cache::default()),
        point_bytes: Vec::new(),
        quote,
        standard,
    };
    // Keep one spelling cache for the whole batch. In particular, outline
    // coordinates and object IDs already appeared in the mesh. Omitting
    // both optional arrays retains the original pair for older callers.
    let mut encoded = Vec::with_capacity(4);
    for rows in [triangles, edges]
        .into_iter()
        .chain(outlines)
        .chain(objects)
    {
        // Object frames share immutable world axes even in a prototype-only reply.
        if encoder.points.is_none() && objects.is_some_and(|items| items.is(rows)) {
            encoder.points = Some(Cache::default());
        }
        encoder.bytes.clear();
        encoder.array(rows.iter(), 0)?;
        encoded.push(PyBytes::new(py, &encoder.bytes));
    }
    PyTuple::new(py, encoded)
}
