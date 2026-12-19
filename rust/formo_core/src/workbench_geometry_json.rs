// SPDX-License-Identifier: GPL-3.0-or-later
//! Compact JSON for the workbench's ordered drawing arrays.

use std::collections::HashMap;
use std::hash::BuildHasherDefault;

use crate::active_edges::ActiveEdges;
use crate::placement_snapshot::drawing_data;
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
    gather_points(
        py,
        pos.as_slice()?.as_chunks::<3>().0.iter().copied(),
        triangles.as_slice()?.as_chunks::<3>().0.iter().copied(),
        edges.as_slice()?.as_chunks::<2>().0.iter().copied(),
    )
}

pub(crate) fn gather_points<'py>(
    py: Python<'py>,
    xyz: impl Iterator<Item = [f64; 3]>,
    triangles: impl Iterator<Item = [i64; 3]>,
    edges: impl Iterator<Item = [i64; 2]>,
) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    let points = xyz
        .map(|[x, y, z]| (x, y, z).into_pyobject(py))
        .collect::<PyResult<Vec<_>>>()?;
    let point = |i: i64| {
        usize::try_from(i)
            .ok()
            .and_then(|n| points.get(n))
            .ok_or_else(|| PyValueError::new_err("invalid placement vertex"))
    };
    let faces = PyList::empty(py);
    for [a, b, c] in triangles {
        faces.append(PyList::new(py, [point(a)?, point(b)?, point(c)?])?)?;
    }
    let lines = PyList::empty(py);
    for [a, b] in edges {
        lines.append(PyList::new(py, [point(a)?, point(b)?])?)?;
    }
    Ok((faces, lines))
}

// The bounded caches only look up machine words, never iterate them.
type Cache<V> = HashMap<u64, V, BuildHasherDefault<CellHasher>>;
type Projected = HashMap<(u64, u64, u64), std::ops::Range<usize>, BuildHasherDefault<CellHasher>>;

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

// Eligibility applies to the actual Python types in an IGZ tree or reply.
// In particular, subclasses can run code during iteration or conversion.
fn ordinary_json(value: &Bound<'_, PyAny>, depth: u8) -> bool {
    if depth > 32 {
        return false;
    }
    if value.is_none()
        || value.is_exact_instance_of::<PyBool>()
        || value.is_exact_instance_of::<PyString>()
    {
        return true;
    }
    if let Ok(number) = value.cast_exact::<PyFloat>() {
        return number.value().is_finite();
    }
    if let Ok(number) = value.cast_exact::<PyInt>() {
        return number.extract::<i64>().is_ok();
    }
    if let Ok(items) = value.cast_exact::<PyList>() {
        return items.iter().all(|item| ordinary_json(&item, depth + 1));
    }
    if let Ok(items) = value.cast_exact::<PyTuple>() {
        return items.iter().all(|item| ordinary_json(&item, depth + 1));
    }
    if let Ok(fields) = value.cast_exact::<PyDict>() {
        return fields.iter().all(|(key, item)| {
            key.cast_exact::<PyString>()
                .is_ok_and(|name| name.to_str().is_ok())
                && ordinary_json(&item, depth + 1)
        });
    }
    false
}

/// The save tree has only finite values and keys that keep the same
/// ordering and identity after Python JSON encoding and decoding.
#[pyfunction]
pub(crate) fn igz_review_ready(data: &Bound<'_, PyAny>) -> bool {
    ordinary_json(data, 0)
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

struct GeometryJson<'a, 'py, const PREVIEW: bool = false> {
    bytes: Vec<u8>,
    numbers: Cache<String>,
    strings: Cache<String>,
    integers: Cache<String>,
    points: Option<Cache<std::ops::Range<usize>>>,
    point_bytes: Vec<u8>,
    projected: Projected,
    quote: &'a Bound<'py, PyAny>,
    standard: &'a Bound<'py, PyAny>,
}

/// A placement style has an object field at a fixed position. Reuse the
/// bytes on either side of that field, preserving the original key order.
/// These caches live only while one array of a reply is being emitted.
#[derive(Default)]
struct PlacementPaint<'py> {
    template: Option<Bound<'py, PyDict>>,
    owner: Option<Bound<'py, PyAny>>,
    split: usize,
    suffix: Vec<u8>,
    row: Vec<u8>,
}

impl<'py> PlacementPaint<'py> {
    fn prepare(
        &mut self,
        json: &mut GeometryJson<'_, 'py>,
        style: Bound<'py, PyDict>,
        owner: Bound<'py, PyAny>,
    ) -> PyResult<()> {
        if !self.template.as_ref().is_some_and(|s| s.is(&style)) {
            let output = std::mem::take(&mut json.bytes);
            let mut split = None;
            for (key, value) in style.iter() {
                json.bytes.push(b',');
                json.string(key.cast::<PyString>()?)?;
                json.bytes.push(b':');
                if key.eq("object")? {
                    split = Some(json.bytes.len());
                } else {
                    json.value(&value, 2)?;
                }
            }
            json.bytes.push(b'}');
            self.split = split.ok_or_else(|| PyValueError::new_err("missing placement owner"))?;
            self.suffix = json.bytes.split_off(self.split);
            self.row = std::mem::replace(&mut json.bytes, output);
            self.template = Some(style);
            self.owner = None;
        }
        if !self.owner.as_ref().is_some_and(|old| old.is(&owner)) {
            self.row.truncate(self.split);
            std::mem::swap(&mut json.bytes, &mut self.row);
            json.value(&owner, 2)?;
            std::mem::swap(&mut json.bytes, &mut self.row);
            self.row.extend_from_slice(&self.suffix);
            self.owner = Some(owner);
        }
        Ok(())
    }
}

impl<'a, 'py, const PREVIEW: bool> GeometryJson<'a, 'py, PREVIEW> {
    fn new(
        quote: &'a Bound<'py, PyAny>,
        standard: &'a Bound<'py, PyAny>,
        share_points: bool,
    ) -> Self {
        Self {
            bytes: Vec::new(),
            numbers: Cache::default(),
            strings: Cache::default(),
            integers: Cache::default(),
            points: share_points.then(Cache::default),
            point_bytes: Vec::new(),
            projected: HashMap::default(),
            quote,
            standard,
        }
    }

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

    // Preview responses have to defer the *entire* reply to the host if
    // any field needs dynamic iteration or a contextual encoding error.
    // This is a per-call buffer. No bytes are sent until it is complete.
    fn standard_value(&mut self, value: &Bound<'py, PyAny>) -> PyResult<bool> {
        if PREVIEW {
            return Ok(false);
        }
        let encoded = self.standard.call1((value,))?.cast_into::<PyString>()?;
        self.bytes.extend_from_slice(encoded.to_str()?.as_bytes());
        Ok(true)
    }

    fn value(&mut self, value: &Bound<'py, PyAny>, depth: usize) -> PyResult<bool> {
        if depth > 32 {
            if PREVIEW {
                return Ok(false);
            }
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
            if PREVIEW && !value.is_exact_instance_of::<PyFloat>() {
                return Ok(false);
            }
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
            if PREVIEW && value.extract::<i64>().is_err() {
                return Ok(false);
            }
            cached(
                &mut self.bytes,
                &mut self.integers,
                value.as_ptr() as u64,
                || Ok(value.repr()?.to_str()?.to_owned()),
            )?;
        } else if let Ok(value) = value.cast::<PyString>() {
            if PREVIEW && !value.is_exact_instance_of::<PyString>() {
                return Ok(false);
            }
            self.string(value)?;
        } else if let Ok(items) = value.cast_exact::<PyList>() {
            return self.array(items.iter(), depth);
        } else if let Ok(items) = value.cast_exact::<PyTuple>() {
            return self.tuple(items, depth);
        } else if let Ok(fields) = value.cast_exact::<PyDict>() {
            // A script can choose non-string IDs. Let the standard encoder
            // handle their key conversion or error for a top-level table.
            if !PREVIEW && depth == 0 && fields.iter().any(|(k, _)| k.cast::<PyString>().is_err()) {
                return self.standard_value(value);
            }
            self.bytes.push(b'{');
            for (i, (key, value)) in fields.iter().enumerate() {
                if i != 0 {
                    self.bytes.push(b',');
                }
                if PREVIEW
                    && !key
                        .cast_exact::<PyString>()
                        .is_ok_and(|s| s.to_str().is_ok())
                {
                    return Ok(false);
                }
                self.string(key.cast::<PyString>()?)?;
                self.bytes.push(b':');
                if !self.value(&value, depth + 1)? {
                    return Ok(false);
                }
            }
            self.bytes.push(b'}');
        } else {
            // Keep stdlib spellings and error handling for exceptional values,
            // including Python number subclasses.
            return self.standard_value(value);
        }
        Ok(true)
    }

    fn tuple(&mut self, items: &Bound<'py, PyTuple>, depth: usize) -> PyResult<bool> {
        if PREVIEW {
            // Projection creates distinct tuples for repeated world positions.
            // Preview bytes stay in one buffer. Remember a range only after
            // all three exact floats have passed the usual checks.
            if items.len() == 3 && depth < 32 {
                let xyz = [items.get_item(0)?, items.get_item(1)?, items.get_item(2)?];
                let bits = |v: &Bound<'py, PyAny>| {
                    v.cast_exact::<PyFloat>().ok().map(|n| n.value().to_bits())
                };
                if let [Some(x), Some(y), Some(z)] = xyz.each_ref().map(bits) {
                    let key = (x, y, z);
                    if let Some(range) = self.projected.get(&key) {
                        self.bytes.extend_from_within(range.clone());
                        return Ok(true);
                    }
                    let start = self.bytes.len();
                    if !self.array(xyz.into_iter(), depth)? {
                        return Ok(false);
                    }
                    if self.projected.len() < CACHE_LIMIT {
                        self.projected.insert(key, start..self.bytes.len());
                    }
                    return Ok(true);
                }
            }
            return self.array(items.iter(), depth);
        }
        // The editable mesh shares the same immutable position tuple in
        // triangles, edges and outlines. All remain alive for this call.
        let key = items.as_ptr() as u64;
        if let Some(range) = self.points.as_ref().and_then(|cache| cache.get(&key)) {
            self.bytes
                .extend_from_slice(&self.point_bytes[range.clone()]);
        } else {
            let start = self.bytes.len();
            if !self.array(items.iter(), depth)? {
                return Ok(false);
            }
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
        Ok(true)
    }

    fn array(
        &mut self,
        values: impl Iterator<Item = Bound<'py, PyAny>>,
        depth: usize,
    ) -> PyResult<bool> {
        self.bytes.push(b'[');
        for (i, value) in values.enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            if !self.value(&value, depth + 1)? {
                return Ok(false);
            }
        }
        self.bytes.push(b']');
        Ok(true)
    }
}

impl<'a, 'py> GeometryJson<'a, 'py> {
    fn active_edges(&mut self, py: Python<'py>, lines: &ActiveEdges) -> PyResult<()> {
        for (i, line) in lines.0.iter().enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            self.bytes.extend_from_slice(b"{\"points\":[");
            self.tuple(line.points[0].bind(py), 3)?;
            self.bytes.push(b',');
            self.tuple(line.points[1].bind(py), 3)?;
            self.bytes.extend_from_slice(b"],\"object\":");
            if let Some(ref id) = line.owner {
                self.string(id.bind(py))?;
            } else {
                self.bytes.extend_from_slice(b"null");
            }
            self.bytes.extend_from_slice(b",\"id\":");
            self.string(line.id.bind(py))?;
            self.bytes.push(b'}');
        }
        Ok(())
    }

    /// The private reply list interleaves dictionaries, active lines and
    /// (drawing, owner, styles) tuples. Group offsets count expanded rows.
    fn drawing_rows(&mut self, rows: &Bound<'py, PyList>, edges: bool) -> PyResult<()> {
        let mut paint = PlacementPaint::default();
        let mut ranges = Vec::new();
        self.bytes.push(b'[');
        for (i, value) in rows.iter().enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            if edges {
                if let Ok(lines) = value.cast::<ActiveEdges>() {
                    self.active_edges(rows.py(), lines.get())?;
                    continue;
                }
            }
            let Some(run) = value.cast_exact::<PyTuple>().ok().filter(|v| v.len() == 3) else {
                self.value(&value, 1)?;
                continue;
            };
            let first = run.get_item(0)?;
            let Some((mesh, shift)) = drawing_data(&first) else {
                self.value(&value, 1)?;
                continue;
            };
            let point = |i| mesh.point(i, shift);
            let styles = run.get_item(2)?.cast_into_exact::<PyTuple>()?;
            let fields = styles
                .get_item(usize::from(edges))?
                .cast_into_exact::<PyDict>()?;
            paint.prepare(self, fields, run.get_item(1)?)?;
            ranges.clear();
            ranges.resize(mesh.xyz.len(), None);
            if edges {
                self.indexed(rows.py(), point, &mesh.edges, &paint.row, &mut ranges)?;
            } else {
                self.indexed(rows.py(), point, &mesh.triangles, &paint.row, &mut ranges)?;
            }
        }
        self.bytes.push(b']');
        Ok(())
    }

    fn indexed<const N: usize>(
        &mut self,
        py: Python<'py>,
        point: impl Fn(usize) -> [f64; 3],
        indices: &[[u32; N]],
        suffix: &[u8],
        ranges: &mut [Option<std::ops::Range<usize>>],
    ) -> PyResult<()> {
        if indices.is_empty() {
            return Err(PyValueError::new_err("empty placement in drawing rows"));
        }
        for (i, row) in indices.iter().enumerate() {
            if i != 0 {
                self.bytes.push(b',');
            }
            self.bytes.extend_from_slice(b"{\"points\":[");
            for (j, &v) in row.iter().enumerate() {
                if j != 0 {
                    self.bytes.push(b',');
                }
                // Indices were checked when the immutable drawing was made.
                let slot = &mut ranges[v as usize];
                if let Some(range) = slot {
                    self.bytes.extend_from_within(range.clone());
                    continue;
                }
                let offset = self.bytes.len();
                self.bytes.push(b'[');
                for (k, x) in point(v as usize).into_iter().enumerate() {
                    if k != 0 {
                        self.bytes.push(b',');
                    }
                    if x.is_finite() {
                        cached(&mut self.bytes, &mut self.numbers, x.to_bits(), || {
                            Ok(PyFloat::new(py, x).repr()?.to_str()?.to_owned())
                        })?;
                    } else {
                        self.standard_value(PyFloat::new(py, x).as_any())?;
                    }
                }
                self.bytes.push(b']');
                *slot = Some(offset..self.bytes.len());
            }
            self.bytes.push(b']');
            self.bytes.extend_from_slice(suffix);
        }
        Ok(())
    }
}

/// Saved views and component previews have no revision or object envelope.
/// Check before emitting any part of the reply. Dynamic values and unusual
/// keys need the host's original iteration order and JSON exception context.
#[pyfunction]
pub(crate) fn workbench_preview_json<'py>(
    value: &Bound<'py, PyAny>,
    quote: &Bound<'py, PyAny>,
    standard: &Bound<'py, PyAny>,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    let mut encoder = GeometryJson::<true>::new(quote, standard, false);
    if !encoder.value(value, 0)? {
        return Ok(None);
    }
    Ok(Some(PyBytes::new(value.py(), &encoder.bytes)))
}

#[pyfunction(signature = (triangles, edges, quote, standard, *, outlines=None, objects=None, members=None))]
pub(crate) fn workbench_geometry_json<'py>(
    triangles: &Bound<'py, PyList>,
    edges: &Bound<'py, PyList>,
    quote: &Bound<'py, PyAny>,
    standard: &Bound<'py, PyAny>,
    outlines: Option<&Bound<'py, PyList>>,
    objects: Option<&Bound<'py, PyList>>,
    members: Option<&Bound<'py, PyTuple>>,
) -> PyResult<Bound<'py, PyTuple>> {
    let py = triangles.py();
    let mut encoder = GeometryJson::<false>::new(
        quote,
        standard,
        outlines.is_some_and(|rows| !rows.is_empty()),
    );
    // Keep one spelling cache for the whole batch. In particular, outline
    // coordinates and object IDs already appeared in the mesh. Omitting
    // both optional arrays retains the original pair for older callers.
    let mut encoded = Vec::with_capacity(4);
    for (index, rows) in [triangles, edges]
        .into_iter()
        .chain(outlines)
        .chain(objects)
        .enumerate()
    {
        // Object frames share immutable world axes even in a prototype-only reply.
        if encoder.points.is_none() && objects.is_some_and(|items| items.is(rows)) {
            encoder.points = Some(Cache::default());
        }
        encoder.bytes.clear();
        if index < 2 && !rows.is_exact_instance_of::<PyList>() {
            encoder.drawing_rows(rows, index == 1)?;
        } else {
            encoder.array(rows.iter(), 0)?;
        }
        encoded.push(PyBytes::new(py, &encoder.bytes));
    }
    // Group frames and instance matrices reuse the coordinates, axes and
    // string IDs from objects. Keep this batch scoped to one response.
    if let Some(members) = members {
        for value in members.iter() {
            encoder.bytes.clear();
            encoder.value(&value, 0)?;
            encoded.push(PyBytes::new(py, &encoder.bytes));
        }
    }
    PyTuple::new(py, encoded)
}
