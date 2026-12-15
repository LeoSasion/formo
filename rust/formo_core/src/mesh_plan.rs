// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, Hash};

use numpy::{PyArray1, PyArray2, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

struct Edge {
    ends: [i64; 2],
    uses: usize,
    curve: i64,
    layer: i64,
    flags: u8,
}

impl Edge {
    fn new(ends: [i64; 2]) -> Self {
        Self { ends, uses: 0, curve: -1, layer: -1, flags: 0 }
    }
}

fn edge_key([a, b]: [i64; 2]) -> [i64; 2] {
    [a.min(b), a.max(b)]
}

/// Both editable batches and deferred plans add the first oriented use of
/// each boundary, then append *all* uses in face order to its radial list.
fn add_boundaries<K: Eq + Hash, S: BuildHasher>(
    rows: &mut Vec<Edge>,
    edge_of: &mut HashMap<K, usize, S>,
    key: impl Fn([i64; 2]) -> K,
    corners: &[i64],
    sizes: &[i64],
    counts: &[i64],
) -> Result<(Vec<i64>, Vec<i64>), &'static str> {
    let mut at = 0usize;
    let mut remaining = sizes.iter();
    let mut segments = Vec::with_capacity(corners.len());
    for (face, &count) in counts.iter().enumerate() {
        if count < 1 {
            return Err("Invalid deferred mesh ring count");
        }
        for _ in 0..count {
            let &size = remaining.next().ok_or("Missing deferred mesh ring")?;
            if size == 0 {
                continue;
            }
            let end = at.checked_add(size as usize).filter(|&i| i <= corners.len());
            let Some(end) = end.filter(|_| size > 0) else {
                return Err("Invalid deferred mesh ring size");
            };
            let ring = &corners[at..end];
            // Legacy JSON can contain an empty ring. NumPy assigned the
            // same closing slot twice, so the last start wins in that case.
            let close = if remaining.as_slice().first() == Some(&0) {
                corners.get(end).ok_or("Invalid welded ring sizes")?
            } else {
                &ring[0]
            };
            for (&a, &b) in ring.iter().zip(ring[1..].iter().chain(std::iter::once(close))) {
                let pair = [a, b];
                let edge = *edge_of.entry(key(pair)).or_insert_with(|| {
                    let slot = rows.len();
                    rows.push(Edge::new(pair));
                    slot
                });
                rows[edge].uses += 1;
                segments.push((edge, face as i64));
            }
            at = end;
        }
    }
    if at != corners.len() || remaining.next().is_some() {
        return Err("Extra deferred mesh ring data");
    }
    let mut offsets = Vec::with_capacity(rows.len() + 1);
    let mut heads = Vec::with_capacity(rows.len());
    offsets.push(0);
    let mut total = 0;
    for row in rows.iter() {
        heads.push(total);
        total += row.uses;
        offsets.push(total as i64);
    }
    let mut incidents = vec![0; total];
    for (edge, face) in segments {
        incidents[heads[edge]] = face;
        heads[edge] += 1;
    }
    Ok((offsets, incidents))
}

type Boundaries<'py> = (
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<i64>>,
);

/// Import fusion needs only the incident face pairs in first-edge order.
/// Use the same radial plan as mesh construction, without exposing the
/// full topology as three NumPy arrays for each tiny component.
#[pyfunction]
pub fn fusion_neighbours(
    py: Python<'_>, corners: Vec<i64>, sizes: Vec<i64>,
) -> PyResult<Vec<(i64, i64)>> {
    py.detach(move || {
        if sizes.iter().any(|&s| s < 3) || corners.iter().any(|&v| v < 0) {
            return Err("Invalid fusion ring");
        }
        let counts = vec![1; sizes.len()];
        let mut rows = Vec::with_capacity(corners.len());
        let mut edge_of = HashMap::with_capacity_and_hasher(
            corners.len(), BuildHasherDefault::<crate::weld::CellHasher>::default());
        let (offsets, incidents) = add_boundaries(
            &mut rows, &mut edge_of, |edge| <(i64, i64)>::from(edge_key(edge)),
            &corners, &sizes, &counts,
        ).map_err(|_| "Invalid fusion ring")?;
        drop(edge_of);
        let mut pairs = Vec::new();
        for (edge, start) in rows.iter().zip(offsets) {
            if edge.uses == 2 && edge.ends[0] != edge.ends[1] {
                let i = start as usize;
                pairs.push((incidents[i], incidents[i + 1]));
            }
        }
        Ok(pairs)
    }).map_err(PyValueError::new_err)
}

type EdgeInsertions = (Vec<i64>, Vec<i64>, Vec<i64>, Vec<i64>);
pub(crate) type EdgeRows = HashMap<(i64, i64), usize, BuildHasherDefault<crate::weld::CellHasher>>;
type RegionPlan = (Vec<[f32; 3]>, Vec<crate::weld::Cell>, Vec<i64>, EdgeInsertions,
                   Option<crate::WeldedPointIndex>);

/// A fresh imported part has neither old vertices nor explicit edge flags.
/// Keep the first-use weld and boundary plan together and give the object
/// builder its lists directly, including the registry in insertion order.
#[pyfunction(signature = (points, sizes, counts, scale, tol2, *, with_index=false))]
pub(crate) fn ordered_region_plan(
    py: Python<'_>, points: &Bound<'_, PyAny>, sizes: Vec<i64>, counts: Vec<i64>,
    scale: f64, tol2: f64, with_index: bool,
) -> PyResult<Option<RegionPlan>> {
    use numpy::PyUntypedArrayMethods;
    let packed = points.extract::<PyReadonlyArray2<'_, f32>>().ok();
    let unpacked;
    let points = if let Some(xyz) = &packed {
        if xyz.shape()[1] != 3 || !xyz.is_c_contiguous() {
            return Err(PyValueError::new_err("Expected contiguous xyz rows"));
        }
        xyz.as_slice()?.as_chunks::<3>().0
    } else {
        unpacked = points.extract::<Vec<[f32; 3]>>()?;
        &unpacked
    };
    py.detach(move || ordered_regions(points, &sizes, &counts, scale, tol2, with_index))
        .map_err(PyValueError::new_err)
}

pub(crate) fn weldable(points: &[[f32; 3]], scale: f64, tol2: f64) -> Result<bool, &'static str> {
    if !scale.is_finite() || scale <= 0.0 || !tol2.is_finite() || tol2 < 0.0 {
        return Err("Invalid weld tolerance");
    }
    let limit = -(i64::MIN as f64) / scale;
    if !points.iter().flatten().all(|&x| f64::from(x).abs() < limit) {
        return Ok(false);
    }
    Ok(true)
}

fn ordered_regions(
    points: &[[f32; 3]], sizes: &[i64], counts: &[i64],
    scale: f64, tol2: f64, with_index: bool,
) -> Result<Option<RegionPlan>, &'static str> {
    if !weldable(points, scale, tol2)? {
        return Ok(None);
    }
    if sizes.iter().any(|&n| n < 1) {
        return Err("Invalid region ring size");
    }
    let (vertices, corners, _) = crate::weld::weld(points, scale, tol2, true);
    let cells = vertices.iter().map(|v| crate::weld::cell(v, scale)).collect();
    let mut rows = Vec::with_capacity(corners.len());
    let mut edge_of = EdgeRows::with_capacity_and_hasher(corners.len(), Default::default());
    let (offsets, incidents) = add_boundaries(
        &mut rows, &mut edge_of, |edge| <(i64, i64)>::from(edge_key(edge)),
        &corners, sizes, counts,
    )?;
    let index = with_index.then(|| crate::WeldedPointIndex {
        positions: crate::weld::ExactPositions::new(&vertices),
        count: vertices.len() as i64,
        edges: Some(edge_of),
    });
    let (a, b) = rows.into_iter().map(|e| (e.ends[0], e.ends[1])).unzip();
    let ends = offsets.into_iter().skip(1).collect();
    Ok(Some((vertices, cells, corners, (a, b, ends, incidents), index)))
}

type PartRows = (Vec<[f32; 3]>, Vec<[[f64; 3]; 2]>);
type DrawingPart<'py> = (Bound<'py, PyArray2<f32>>, Bound<'py, numpy::PyArray3<f64>>);

/// A small placement drawn with hard edges alone. Reuse the same sequential
/// weld and boundary order as a transformed editable copy. Every source
/// edge must be accounted for. Loose wires or ambiguous endpoints still
/// need the editable registry to resolve them in source order.
#[pyfunction]
pub(crate) fn drawing_part<'py>(
    py: Python<'py>,
    points: &Bound<'py, PyAny>,
    sizes: Vec<i64>,
    edges: &Bound<'py, PyAny>,
    scale: f64,
    tol2: f64,
) -> PyResult<Option<DrawingPart<'py>>> {
    let counts = vec![1; sizes.len()];
    let plan = ordered_region_plan(py, points, sizes, counts, scale, tol2, true)?;
    let Some((corners, ends)) = part_rows(plan, |index| {
        Ok(index.edge_rows(py, edges)?.iter().all(|&id| id >= 0))
    })? else {
        return Ok(None);
    };
    let n = corners.len();
    let m = ends.len();
    Ok(Some((
        PyArray1::from_vec(py, corners.into_flattened()).reshape([n, 3])?,
        PyArray1::from_vec(py, ends.into_flattened().into_flattened()).reshape([m, 2, 3])?,
    )))
}

/// Local positions mapped by the same translation as a workbench snapshot
/// are already f32. Feed them to the weld and endpoint index directly.
pub(crate) fn placed_part(
    points: &[[f32; 3]], sizes: &[i64], edges: &[[[f32; 3]; 2]],
    scale: f64, tol2: f64,
) -> PyResult<Option<PartRows>> {
    let counts = vec![1; sizes.len()];
    let plan = ordered_regions(points, sizes, &counts, scale, tol2, true)
        .map_err(PyValueError::new_err)?;
    part_rows(plan, |index| {
        let Some(rows) = index.edges.as_ref() else { return Ok(false); };
        Ok(edges.iter().all(|edge| {
            let [a, b] = edge.map(|p| index.positions.id(p));
            ordered_edge(rows, a, b) >= 0
        }))
    })
}

pub(crate) fn ordered_edge(edges: &EdgeRows, a: i64, b: i64) -> i64 {
    if a < 0 || b < 0 {
        -1
    } else if a == b {
        -2
    } else {
        edges.get(&(a.min(b), a.max(b))).map_or(-2, |&id| id as i64)
    }
}

fn part_rows(
    plan: Option<RegionPlan>,
    complete: impl FnOnce(&crate::WeldedPointIndex) -> PyResult<bool>,
) -> PyResult<Option<PartRows>> {
    let Some((pos, _, ids, (a, b, _, _), Some(index))) = plan else {
        return Ok(None);
    };
    if !complete(&index)? {
        return Ok(None);
    }
    let corners: Vec<_> = ids.into_iter().map(|i| pos[i as usize]).collect();
    let ends: Vec<_> = a
        .into_iter()
        .zip(b)
        .map(|(i, j)| {
            [
                pos[i as usize].map(f64::from),
                pos[j as usize].map(f64::from),
            ]
        })
        .collect();
    Ok(Some((corners, ends)))
}

/// Unlike a deferred plan these corners already refer to welded vertices.
/// The caller owns existing Edge objects, including any explicit edge flags.
#[pyfunction]
pub fn welded_boundaries<'py>(
    py: Python<'py>,
    vertices: i64,
    corners: PyReadonlyArray1<'py, i64>,
    sizes: PyReadonlyArray1<'py, i64>,
    counts: PyReadonlyArray1<'py, i64>,
) -> PyResult<Boundaries<'py>> {
    let corners = corners.as_slice()?;
    let sizes = sizes.as_slice()?;
    let counts = counts.as_slice()?;
    let (ends, offsets, incidents) = py.detach(|| {
        if vertices < 0 || corners.iter().any(|&x| x < 0 || x >= vertices) {
            return Err("Invalid welded vertex index");
        }
        let fits = |items: &[i64], total: usize, minimum: i64| {
            items.iter().try_fold(total, |n, &size| {
                if size < minimum { None } else { n.checked_sub(size as usize) }
            }) == Some(0)
        };
        if sizes.last() == Some(&0) || !fits(sizes, corners.len(), 0) {
            return Err("Invalid welded ring sizes");
        }
        if !fits(counts, sizes.len(), 1) {
            return Err("Invalid welded ring counts");
        }
        let mut rows = Vec::with_capacity(corners.len());
        // As in the weld registry, order comes from first use, never
        // hash iteration. Here each packed edge hashes as a single i64.
        let mut edge_of = HashMap::with_capacity_and_hasher(
            corners.len(), BuildHasherDefault::<crate::weld::CellHasher>::default());
        // The editable builder and its explicit edge map pack undirected
        // ids as min(a,b)*vertices + max(a,b) in a NumPy int64 array.
        let packed = |[a, b]: [i64; 2]| a.min(b).wrapping_mul(vertices).wrapping_add(a.max(b));
        let (offsets, incidents) =
            add_boundaries(&mut rows, &mut edge_of, packed, corners, sizes, counts)?;
        drop(edge_of);
        let ends: Vec<_> = rows.into_iter().flat_map(|edge| edge.ends).collect();
        Ok((ends, offsets, incidents))
    }).map_err(PyValueError::new_err)?;
    let n = ends.len() / 2;
    Ok((PyArray1::from_vec(py, ends).reshape([n, 2])?,
        PyArray1::from_vec(py, offsets), PyArray1::from_vec(py, incidents)))
}

/// The two smoothing passes compare the same normals. An explicit group
/// can also soften a steeper edge, including a zero-length normal.
struct Smoothing<'a> {
    pairs: &'a [[i64; 2]],
    groups: Option<&'a [bool]>,
    threshold: f64,
    crease: f64,
}

impl Smoothing<'_> {
    fn select<N>(&self, normals: &[(N, bool)],
                 dot: impl Fn(&N, &N) -> PyResult<f32>) -> PyResult<Vec<usize>> {
        let mut selected = Vec::new();
        for (i, &[a, b]) in self.pairs.iter().enumerate() {
            let (v, short_v) = &normals[a as usize];
            let (w, short_w) = &normals[b as usize];
            let cosine = f64::from(dot(v, w)?.abs());
            let grouped = self.groups.is_some_and(|g| g[i]);
            if cosine > self.threshold || (grouped && (*short_v || *short_w || cosine > self.crease)) {
                selected.push(i);
            }
        }
        Ok(selected)
    }
}

/// One Newell normal per referenced face. Corners index the welded positions.
/// Pairs already exclude material boundaries and non-manifold edges.
#[pyfunction]
#[pyo3(signature = (points, corners, sizes, pairs, threshold, hypot, *, groups=None, crease=0.17, qt_vector=None))]
pub fn smooth_edge_indices<'py>(
    py: Python<'py>,
    points: PyReadonlyArray2<'_, f32>,
    corners: PyReadonlyArray1<'_, i64>,
    sizes: PyReadonlyArray1<'_, i64>,
    pairs: PyReadonlyArray2<'_, i64>,
    threshold: f64,
    hypot: Option<&str>,
    groups: Option<PyReadonlyArray1<'_, bool>>,
    crease: f64,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Bound<'py, PyArray1<usize>>> {
    use crate::facegeom::{length, mesh_normal_from_newell, newell, V3};
    use numpy::PyUntypedArrayMethods;

    let corners = corners.as_slice()?;
    let sizes = sizes.as_slice()?;
    if !points.is_c_contiguous() || points.shape()[1] != 3
        || sizes.iter().try_fold(corners.len(), |n, &size| {
            usize::try_from(size).ok().and_then(|s| n.checked_sub(s))
        }) != Some(0)
    {
        return Err(PyValueError::new_err("Invalid smooth face sizes"));
    }
    let points = points.as_slice()?.as_chunks::<3>().0;
    if corners.iter().any(|&v| v < 0 || v as usize >= points.len()) {
        return Err(PyValueError::new_err("Invalid smooth vertex index"));
    }
    let groups = groups.as_ref().map(|a| a.as_slice()).transpose()?;
    if !pairs.is_c_contiguous() || pairs.shape()[1] != 2
        || pairs.as_slice()?.iter().any(|&f| f < 0 || f as usize >= sizes.len())
        || groups.is_some_and(|g| g.len() != pairs.shape()[0])
    {
        return Err(PyValueError::new_err("Invalid smooth face pairs"));
    }
    let rule = Smoothing {
        pairs: pairs.as_slice()?.as_chunks::<2>().0, groups, threshold, crease,
    };
    let mut end = 0;
    let raw = sizes.iter().map(|&size| {
        let start = end;
        end += size as usize;
        if size < 3 {
            V3(0., 0., 1.)
        } else {
            newell(corners[start..end].iter().map(|&v| {
                let [x, y, z] = points[v as usize];
                V3(x, y, z)
            }))
        }
    });
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        let selected = py.detach(|| {
            let normals: Vec<_> = raw.map(|v| {
                let n = mesh_normal_from_newell(v, length(v, h));
                (n, groups.is_some() && f64::from(length(n, h)) < 1e-9)
            }).collect();
            rule.select(&normals, |a, b| Ok(a.dot(*b, h)))
        })?;
        return Ok(PyArray1::from_vec(py, selected));
    }
    // If no calibrated formula describes this platform, Qt supplies only
    // vector arithmetic. Newell accumulation and edge selection stay here.
    let vector = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    let dot = vector.getattr("dotProduct")?;
    let mut normals = Vec::with_capacity(sizes.len());
    for V3(x, y, z) in raw {
        let v = vector.call1((x, y, z))?;
        let len: f64 = v.call_method0("length")?.extract()?;
        let n = if len < 1e-9 {
            vector.call1((0., 0., 1.))?
        } else {
            v.call_method1("__truediv__", (len,))?
        };
        let short = groups.is_some() && n.call_method0("length")?.extract::<f64>()? < 1e-9;
        normals.push((n, short));
    }
    let selected = rule.select(&normals, |a, b| dot.call1((a, b))?.extract())?;
    Ok(PyArray1::from_vec(py, selected))
}

type Topology<'py> = (
    Bound<'py, PyArray2<i64>>,
    Bound<'py, PyArray1<bool>>,
    Bound<'py, PyArray1<bool>>,
    Option<Vec<Option<i64>>>,
    Option<Vec<Option<i64>>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<i64>>,
    Bound<'py, PyArray1<i64>>,
);

/// Construct a deferred mesh's edge list and its face incidences in the
/// order the editable mesh would build them, using the welded vertex IDs.
#[pyfunction]
pub fn planned_topology<'py>(
    py: Python<'py>,
    inverse: PyReadonlyArray1<'py, i64>,
    edges: PyReadonlyArray2<'py, i64>,
    rings: PyReadonlyArray1<'py, i64>,
    sizes: PyReadonlyArray1<'py, i64>,
    counts: PyReadonlyArray1<'py, i64>,
    flags: Option<PyReadonlyArray1<'py, u8>>,
    curves: Option<PyReadonlyArray1<'py, i64>>,
    layers: Option<PyReadonlyArray1<'py, i64>>,
) -> PyResult<Topology<'py>> {
    let inverse = inverse.as_slice()?;
    let edges = edges.as_array();
    let rings = rings.as_slice()?;
    let sizes = sizes.as_slice()?;
    let counts = counts.as_slice()?;
    let flags = flags.as_ref().map(|a| a.as_slice()).transpose()?;
    let curves = curves.as_ref().map(|a| a.as_slice()).transpose()?;
    let layers = layers.as_ref().map(|a| a.as_slice()).transpose()?;
    topology(py, inverse, edges, rings, sizes, counts, flags, curves, layers)
}

type PackedTopology<'py> = (
    Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i64>>, Topology<'py>,
);

/// Standard IGZ blocks store edge and ring references as packed signed
/// 32-bit rows. Widen only the two columns the returned Plan retains.
/// A non-standard array is left to the host's NumPy input conversions.
#[pyfunction]
pub(crate) fn planned_i32_topology<'py>(
    py: Python<'py>,
    inverse: &Bound<'py, PyAny>,
    edges: &Bound<'py, PyAny>,
    rings: &Bound<'py, PyAny>,
    sizes: &Bound<'py, PyAny>,
    counts: &Bound<'py, PyAny>,
    flags: Option<&Bound<'py, PyAny>>,
) -> PyResult<Option<PackedTopology<'py>>> {
    use numpy::PyUntypedArrayMethods;
    macro_rules! packed {
        ($column:expr, $array:ty) => {{
            let Ok(a) = $column.cast_exact::<$array>() else { return Ok(None); };
            if !a.is_c_contiguous() || !a.is_aligned() { return Ok(None); }
            let Ok(r) = a.try_readonly() else { return Ok(None); };
            r
        }};
    }
    let inverse = packed!(inverse, PyArray1<i64>);
    let edges = packed!(edges, PyArray2<i32>);
    let rings = packed!(rings, PyArray1<i32>);
    let sizes = packed!(sizes, PyArray1<i32>);
    let counts = packed!(counts, PyArray1<i32>);
    let flags = match flags {
        Some(f) => Some(packed!(f, PyArray1<u8>)),
        None => None,
    };
    let sizes = sizes.cast_array::<i64>(false)?;
    let counts = counts.cast_array::<i64>(false)?;
    let plan = topology(
        py, inverse.as_slice()?, edges.as_array(), rings.as_slice()?,
        sizes.readonly().as_slice()?, counts.readonly().as_slice()?,
        flags.as_ref().map(|f| f.as_slice()).transpose()?, None, None,
    )?;
    Ok(Some((sizes, counts, plan)))
}

#[allow(clippy::too_many_arguments)]
fn topology<'py, I: Into<i64> + Copy + Send + Sync>(
    py: Python<'py>,
    inverse: &[i64],
    edges: numpy::ndarray::ArrayView2<'_, I>,
    rings: &[I],
    sizes: &[i64],
    counts: &[i64],
    flags: Option<&[u8]>,
    curves: Option<&[i64]>,
    layers: Option<&[i64]>,
) -> PyResult<Topology<'py>> {
    let n = edges.nrows();
    if edges.ncols() != 2 || flags.is_some_and(|a| a.len() != n)
        || curves.is_some_and(|a| a.len() != n) || layers.is_some_and(|a| a.len() != n)
    {
        return Err(PyValueError::new_err("Invalid deferred mesh edge arrays"));
    }

    let (ends, soft, hidden, curve, layer, corners, offsets, incidents) = py.detach(|| {
        let vertex = |row: I| inverse.get(row.into() as usize).copied().ok_or("Invalid vertex index");
        let mut rows = Vec::with_capacity(n);
        // Use the same undirected pair table as ordered_regions. Output
        // order is given by the first visit, never by map iteration.
        let mut edge_of = EdgeRows::with_capacity_and_hasher(n, Default::default());
        let key = |edge| <(i64, i64)>::from(edge_key(edge));
        for (i, e) in edges.rows().into_iter().enumerate() {
            let pair = [vertex(e[0])?, vertex(e[1])?];
            if pair[0] == pair[1] {
                continue;
            }
            let slot = *edge_of.entry(key(pair)).or_insert_with(|| {
                let slot = rows.len();
                rows.push(Edge::new(pair));
                slot
            });
            if let Some(flags) = flags {
                let row = &mut rows[slot];
                row.flags |= flags[i];
                if let Some(c) = curves.map(|a| a[i]).filter(|&c| c >= 0) {
                    row.curve = c;
                }
                if let Some(l) = layers.map(|a| a[i]).filter(|&l| l >= 0) {
                    row.layer = l;
                }
            }
        }
        let corners = rings.iter().copied().map(vertex).collect::<Result<Vec<_>, _>>()?;
        if sizes.contains(&0) {
            return Err("Invalid deferred mesh ring size");
        }
        let (offsets, incidents) =
            add_boundaries(&mut rows, &mut edge_of, key, &corners, sizes, counts)?;
        drop(edge_of);
        let ends: Vec<_> = rows.iter().flat_map(|e| e.ends).collect();
        let soft = rows.iter().map(|e| e.flags & 1 != 0).collect();
        let hidden = rows.iter().map(|e| e.flags & 2 != 0).collect();
        // Unlabelled meshes need no per-edge Python metadata conversion.
        let curve = (flags.is_some() && curves.is_some()).then(|| {
            rows.iter().map(|e| (e.curve >= 0).then_some(e.curve)).collect()
        });
        let layer = (flags.is_some() && layers.is_some()).then(|| {
            rows.iter().map(|e| (e.layer >= 0).then_some(e.layer)).collect()
        });
        Ok((ends, soft, hidden, curve, layer, corners, offsets, incidents))
    }).map_err(PyValueError::new_err)?;

    let edge_count = ends.len() / 2;
    Ok((
        PyArray1::from_vec(py, ends).reshape([edge_count, 2])?,
        PyArray1::from_vec(py, soft),
        PyArray1::from_vec(py, hidden),
        curve,
        layer,
        PyArray1::from_vec(py, corners),
        PyArray1::from_vec(py, offsets),
        PyArray1::from_vec(py, incidents),
    ))
}

/// First occurrence of each point ID, and the corresponding on-disk index
/// of every corner. An editable mesh supplies sparse object identities. A
/// deferred mesh supplies numbered vertices, permitting direct addressing.
#[pyfunction]
pub fn first_use_indices<'py>(
    py: Python<'py>, ids: PyReadonlyArray1<'py, i64>, vertex_count: Option<usize>,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i32>>)> {
    first_use(py, ids.as_slice()?, vertex_count)
}

/// The exporters keep Qt point identity for texture mapping and
/// shading. Resolve an ordered triangulation into the original objects
/// directly, without a nested Python list of temporary integer triples.
#[pyfunction]
pub(crate) fn triangle_objects<'py>(
    py: Python<'py>,
    corners: &Bound<'py, pyo3::types::PyList>,
    indices: PyReadonlyArray2<'_, u32>,
    offsets: PyReadonlyArray1<'_, usize>,
) -> PyResult<Bound<'py, pyo3::types::PyList>> {
    use numpy::PyUntypedArrayMethods;
    use pyo3::types::{PyList, PyTuple};

    if indices.shape()[1] != 3 || !indices.is_c_contiguous() || !indices.is_aligned()
        || !offsets.is_aligned()
    {
        return Err(PyValueError::new_err("invalid triangle rows"));
    }
    let offsets = offsets.as_slice()?;
    let rows = indices.as_slice()?.as_chunks::<3>().0;
    if offsets.first() != Some(&0) || offsets.last() != Some(&rows.len())
        || offsets.windows(2).any(|ab| ab[0] > ab[1])
    {
        return Err(PyValueError::new_err("invalid triangle indices or offsets"));
    }
    // get_item retains the original list indexing error for a model
    // edited between normal calculation and resolving the corners.
    let faces = PyList::empty(py);
    for ab in offsets.windows(2) {
        let face = PyList::empty(py);
        for &[a, b, c] in &rows[ab[0]..ab[1]] {
            face.append(PyTuple::new(py, [
                corners.get_item(a as usize)?,
                corners.get_item(b as usize)?,
                corners.get_item(c as usize)?,
            ])?)?;
        }
        faces.append(face)?;
    }
    Ok(faces)
}

/// Mark only by identity. The caller holds the model, including all keys
/// and rings, throughout the scan. Never hash vertices or compare positions.
#[pyfunction]
pub fn mesh_debris<'py>(
    vertices: &Bound<'py, pyo3::types::PyList>,
    isolated: &Bound<'py, pyo3::types::PyList>,
    rings: &Bound<'py, PyAny>,
    registry: &Bound<'py, pyo3::types::PyDict>,
    displaced: &Bound<'py, pyo3::types::PyDict>,
) -> PyResult<(
    usize,
    Option<Vec<Bound<'py, PyAny>>>,
    Vec<Bound<'py, PyAny>>,
    Vec<Vec<Bound<'py, PyAny>>>,
)> {
    type IdSet = std::collections::HashSet<u64, BuildHasherDefault<crate::weld::CellHasher>>;
    let mut gone: IdSet = isolated.iter().map(|v| v.as_ptr() as u64).collect();
    if !gone.is_empty() {
        for ring in rings.try_iter()? {
            for vertex in ring?.try_iter()? {
                gone.remove(&(vertex?.as_ptr() as u64));
            }
            if gone.is_empty() {
                break;
            }
        }
    }
    let mut live = IdSet::with_capacity_and_hasher(vertices.len(), Default::default());
    let mut kept = (!gone.is_empty()).then(|| Vec::with_capacity(vertices.len()));
    for vertex in vertices.iter() {
        let id = vertex.as_ptr() as u64;
        if !gone.contains(&id) {
            live.insert(id);
            if let Some(out) = kept.as_mut() {
                out.push(vertex);
            }
        }
    }
    let ghosts = registry.iter().filter_map(|(key, v)| {
        (!live.contains(&(v.as_ptr() as u64))).then_some(key)
    }).collect();
    let mut queues = Vec::with_capacity(displaced.len());
    for (_, queue) in displaced.iter() {
        let mut remaining = Vec::new();
        for item in queue.try_iter()? {
            let v = item?;
            if live.contains(&(v.as_ptr() as u64)) {
                remaining.push(v);
            }
        }
        queues.push(remaining);
    }
    Ok((gone.len(), kept, ghosts, queues))
}

// A plain IFC attribute contains an integer ID, two strings, and an
// optional UID. They determine its sorted JSON key without allocating
// one JSON object and one encoded string for every face.
type IfcTag = (i64, String, String, Option<String>);

fn ifc_tag_key(raw: &Bound<'_, PyAny>) -> Option<IfcTag> {
    use pyo3::types::{PyDict, PyInt, PyString};
    let attrs = raw.cast_exact::<PyDict>().ok()?;
    if attrs.len() != 1 {
        return None;
    }
    let (name, value) = attrs.iter().next()?;
    if name.cast_exact::<PyString>().ok()?.to_str().ok()? != "ifc" {
        return None;
    }
    let tag = value.cast_exact::<PyDict>().ok()?;
    let (mut id, mut class, mut label, mut uid) = (None, None, None, None);
    for (key, value) in tag.iter() {
        let text = || {
            Some(
                value
                    .cast_exact::<PyString>()
                    .ok()?
                    .to_str()
                    .ok()?
                    .to_owned(),
            )
        };
        match key.cast_exact::<PyString>().ok()?.to_str().ok()? {
            "id" => id = Some(value.cast_exact::<PyInt>().ok()?.extract::<i64>().ok()?),
            "class" => class = Some(text()?),
            "name" => label = Some(text()?),
            "uid" => uid = Some(text()?),
            _ => return None,
        }
    }
    Some((id?, class?, label?, uid))
}

/// Number the leading run of simple tags in first-use order. Stop before
/// a face that needs the writer's full JSON or hole processing rules.
#[pyfunction]
pub fn igz_tag_indices<'py>(
    py: Python<'py>,
    faces: &Bound<'py, pyo3::types::PyList>,
    face_type: &Bound<'py, pyo3::types::PyType>,
) -> Option<(Vec<usize>, Bound<'py, PyArray1<i32>>)> {
    use pyo3::types::PyList;
    let mut table = HashMap::new();
    let mut first = Vec::new();
    let mut indices = Vec::with_capacity(faces.len().min(4096));
    // The host has verified the three member descriptors. Access plain
    // slots only. Custom iteration or a nested hole can change later tags.
    let attrs = pyo3::intern!(py, "attrs");
    let outer = pyo3::intern!(py, "loop");
    let holes = pyo3::intern!(py, "hole_loops");
    let simple = |face: Bound<'py, PyAny>| {
        if !face.get_type().is(face_type) {
            return None;
        }
        let row = ifc_tag_key(&face.getattr(attrs).ok()?)?;
        face.getattr(outer).ok()?.cast_exact::<PyList>().ok()?;
        if !face
            .getattr(holes)
            .ok()?
            .cast_exact::<PyList>()
            .ok()?
            .is_empty()
        {
            return None;
        }
        Some(row)
    };
    for (i, row) in faces.iter().map_while(simple).enumerate() {
        let next = i32::try_from(table.len()).ok()?;
        let index = table.entry(row).or_insert_with(|| {
            first.push(i);
            next
        });
        indices.push(*index);
    }
    if indices.is_empty() && !faces.is_empty() {
        return None;
    }
    Some((first, PyArray1::from_vec(py, indices)))
}

/// First-use numbering by identity for the editable writer. The corner
/// list retains the vertices; do not call user hash or equality methods.
#[pyfunction]
pub fn first_use_objects<'py>(
    py: Python<'py>, corners: &Bound<'py, pyo3::types::PyList>,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i32>>)> {
    let ids: Vec<_> = corners.iter().map(|v| v.as_ptr() as usize as i64).collect();
    first_use(py, &ids, None)
}

fn first_use<'py>(
    py: Python<'py>, ids: &[i64], vertex_count: Option<usize>,
) -> PyResult<(Bound<'py, PyArray1<i64>>, Bound<'py, PyArray1<i32>>)> {
    let (first, indices) = py.detach(|| first_rows(ids, vertex_count))
        .map_err(PyValueError::new_err)?;
    Ok((PyArray1::from_vec(py, first), PyArray1::from_vec(py, indices)))
}

pub(crate) fn first_rows(
    ids: &[i64], vertex_count: Option<usize>,
) -> Result<(Vec<i64>, Vec<i32>), &'static str> {
    // An export block has up to 4096 faces. Reserve the typical shared
    // grid, but don't size the hash table to the full IGZ document.
    let reserve = ids.len().min(4096);
    let mut first = Vec::with_capacity(reserve);
    let mut indices = Vec::with_capacity(ids.len());
    let mut allocate = |i: usize| {
        let index = i32::try_from(first.len()).map_err(|_| "Too many IGZ vertices")?;
        first.push(i as i64);
        Ok::<_, &'static str>(index)
    };
    if let Some(n) = vertex_count.filter(|&n| n <= ids.len()) {
        let mut ranks = vec![-1i32; n];
        for (i, &id) in ids.iter().enumerate() {
            let rank = ranks.get_mut(id as usize).ok_or("Invalid IGZ vertex index")?;
            if *rank < 0 {
                *rank = allocate(i)?;
            }
            indices.push(*rank);
        }
    } else {
        let mut ranks = HashMap::with_capacity(reserve);
        for (i, &id) in ids.iter().enumerate() {
            use std::collections::hash_map::Entry;
            if vertex_count.is_some_and(|n| id as usize >= n) {
                return Err("Invalid IGZ vertex index");
            }
            let rank = match ranks.entry(id) {
                Entry::Occupied(e) => *e.get(),
                Entry::Vacant(e) => *e.insert(allocate(i)?),
            };
            indices.push(rank);
        }
    }
    Ok((first, indices))
}

/// Oriented chain of (edge, start, end) identities. The first vertex with
/// degree one in encounter order wins. In a loop only the *vertex* of the
/// seed is special: another edge at it may have been encountered first.
fn directed_chain(
    rows: &[[i64; 3]], seed: i64,
) -> Result<Option<Vec<i64>>, &'static str> {
    if rows.is_empty() {
        return Err("expected nonempty edge triples");
    }
    if rows.len() == 1 {
        return Ok(Some(vec![1]));
    }
    let mut by_vertex: HashMap<i64, Vec<usize>> = HashMap::with_capacity(rows.len());
    let mut first = HashMap::with_capacity(rows.len());
    for (i, &[id, a, b]) in rows.iter().enumerate() {
        let j = *first.entry(id).or_insert(i);
        if rows[j] != rows[i] {
            return Err("inconsistent edge identity");
        }
        by_vertex.entry(a).or_default().push(j);
        by_vertex.entry(b).or_default().push(j);
    }
    let mut v = rows.iter().flat_map(|&[_, a, b]| [a, b])
        .find(|v| by_vertex[v].len() == 1).unwrap_or(seed);
    // Consume each incidence at most once, including branches and loops.
    for edges in by_vertex.values_mut() {
        edges.reverse();
    }
    let mut seen = vec![false; rows.len()];
    let mut walk = Vec::with_capacity(rows.len());
    while walk.len() < rows.len() {
        let Some(edges) = by_vertex.get_mut(&v) else { return Ok(None) };
        let Some(j) = edges.pop() else { break };
        if std::mem::replace(&mut seen[j], true) {
            continue;
        }
        let [_, a, b] = rows[j];
        let rank = j as i64 + 1;
        walk.push(if v == a { rank } else { -rank });
        v = if v == a { b } else { a };
    }
    Ok(Some(walk))
}

/// Signed one-based row indices. A missing seed has no starting incidence.
#[pyfunction]
pub fn ordered_chain(
    py: Python<'_>, rows: Vec<[i64; 3]>, seed: i64,
) -> PyResult<Option<Vec<i64>>> {
    py.detach(|| directed_chain(&rows, seed)).map_err(PyValueError::new_err)
}

/// Check radial and plane error and the range of chord lengths in one
/// ordered pass. Subtract the first point before subtracting the local
/// centre. Vector operations round to f32, scalar comparisons stay f64.
fn uniform_curve(
    points: &[[f32; 3]], center: [f32; 3], normal: [f32; 3], radius: f64,
    tol: f64, closed: bool,
    norm: impl Fn(crate::facegeom::V3) -> PyResult<f64>,
    dot: impl Fn(crate::facegeom::V3, crate::facegeom::V3) -> PyResult<f64>,
) -> PyResult<bool> {
    use crate::facegeom::V3;
    let vector = |[x, y, z]: [f32; 3]| V3(x, y, z);
    let (o, c, n) = (vector(points[0]), vector(center), vector(normal));
    let mut previous = o.sub(o);
    let (mut low, mut high) = (0., 0.);
    for (i, &p) in points.iter().enumerate() {
        let q = vector(p).sub(o);
        let d = q.sub(c);
        if (norm(d)? - radius).abs() > tol || dot(d, n)?.abs() > tol {
            return Ok(false);
        }
        if i > 0 {
            let chord = norm(q.sub(previous))?;
            // As with Python min/max, a NaN in the first slot stays first.
            if i == 1 || chord < low {
                low = chord;
            }
            if i == 1 || chord > high {
                high = chord;
            }
        }
        previous = q;
    }
    if closed {
        let chord = norm(o.sub(o).sub(previous))?;
        if chord < low {
            low = chord;
        }
        if chord > high {
            high = chord;
        }
    }
    let uneven = high - low > 2. * tol;
    Ok(!uneven)
}

#[pyfunction]
#[pyo3(signature=(points,center,normal,radius,tol,closed,hypot,*,qt_vector=None))]
pub fn regular_curve(
    py: Python<'_>, points: Vec<[f32; 3]>, center: [f32; 3], normal: [f32; 3],
    radius: f64, tol: f64, closed: bool, hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<bool> {
    if points.len() < 3 {
        return Err(PyValueError::new_err("expected at least three points and two xyz vectors"));
    }
    if let Some(mode) = hypot {
        let h = crate::hypot_of(mode)?;
        return py.detach(|| uniform_curve(
            &points, center, normal, radius, tol, closed,
            |p| Ok(f64::from(crate::facegeom::length(p, h))),
            |p, n| Ok(f64::from(p.dot(n, h))),
        ));
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    let point = |crate::facegeom::V3(x, y, z)| ty.call1((x, y, z));
    let axis = ty.call1((normal[0], normal[1], normal[2]))?;
    let dot = ty.getattr("dotProduct")?;
    uniform_curve(
        &points, center, normal, radius, tol, closed,
        |p| point(p)?.call_method0("length")?.extract(),
        |p, _| dot.call1((point(p)?, &axis))?.extract(),
    )
}

/// COLLADA readers may fan-triangulate a polylist. Reject every turn
/// below twice the export threshold, including nearly straight ones.
/// A NaN is unordered, matching the original strict comparison.
fn strict_turns(
    ring: &[[f32; 3]], normal: [f32; 3],
    mut turn: impl FnMut(crate::facegeom::V3, crate::facegeom::V3, crate::facegeom::V3) -> PyResult<f64>,
) -> PyResult<bool> {
    let point = |[x, y, z]: [f32; 3]| crate::facegeom::V3(x, y, z);
    let n = point(normal);
    for i in 0..ring.len() {
        let a = point(ring[if i == 0 { ring.len() - 1 } else { i - 1 }]);
        let b = point(ring[i]);
        let c = point(ring[(i + 1) % ring.len()]);
        if turn(b.sub(a), c.sub(b), n)? < 2e-9 {
            return Ok(false);
        }
    }
    Ok(true)
}

type PolygonRows = (Vec<bool>, Option<Vec<[f32; 3]>>);

/// If normals are omitted, the input is a block of actual Mesh faces
/// and the same Newell normals will be needed by the smoothing pass.
#[pyfunction]
#[pyo3(signature=(rings, normals, hypot, *, qt_vector=None))]
pub fn strict_polygons(
    py: Python<'_>, rings: Vec<Vec<[f32; 3]>>, normals: Option<Vec<[f32; 3]>>, hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<PolygonRows> {
    if normals.as_ref().is_some_and(|n| n.len() != rings.len()) {
        return Err(PyValueError::new_err("expected one normal per polygon"));
    }
    if let Some(mode) = hypot {
        use crate::facegeom::{mesh_normal, V3};
        let h = crate::hypot_of(mode)?;
        return py.detach(move || {
            let mut flags = Vec::with_capacity(rings.len());
            let mut generated = normals.is_none().then(|| Vec::with_capacity(rings.len()));
            let mut scratch = Vec::new();
            for (i, ring) in rings.iter().enumerate() {
                let normal = if let Some(known) = &normals {
                    known[i]
                } else {
                    scratch.clear();
                    scratch.extend(ring.iter().map(|&[x, y, z]| V3(x, y, z)));
                    let V3(x, y, z) = mesh_normal(&scratch, h);
                    [x, y, z]
                };
                flags.push(strict_turns(ring, normal, |a, b, n| {
                    Ok(f64::from(a.cross(b, h).dot(n, h)))
                })?);
                if let Some(out) = &mut generated {
                    out.push(normal);
                }
            }
            Ok((flags, generated))
        });
    }
    let normals = normals.ok_or_else(|| PyValueError::new_err("expected one normal per polygon"))?;
    let vector = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    let point = |crate::facegeom::V3(x, y, z)| vector.call1((x, y, z));
    let cross = vector.getattr("crossProduct")?;
    let dot = vector.getattr("dotProduct")?;
    let flags = rings.iter().zip(normals).map(|(ring, normal)| {
        let axis = vector.call1((normal[0], normal[1], normal[2]))?;
        strict_turns(ring, normal, |a, b, _| {
            dot.call1((cross.call1((point(a)?, point(b)?))?, &axis))?.extract()
        })
    }).collect::<PyResult<_>>()?;
    Ok((flags, None))
}

/// Emit a COLLADA list of counts or indices with no trailing whitespace.
/// Values are internal list positions and lengths, never file input.
#[pyfunction]
pub(crate) fn dae_indices(py: Python<'_>, values: Vec<i64>) -> String {
    use std::fmt::Write;
    py.detach(move || {
        let mut out = String::with_capacity(values.len() * 4);
        for value in values {
            if !out.is_empty() {
                out.push(' ');
            }
            // Writing to a String cannot fail.
            let _ = write!(out, "{value}");
        }
        out
    })
}

struct HoleBounds {
    area: f64,
    lo: [f64; 3],
    hi: [f64; 3],
}

/// Faces that might have a nested hole, in face order. The exact containment
/// test still uses the same rules as the editable mesh writer.
#[pyfunction]
pub fn nested_hole_faces(
    py: Python<'_>, pos: PyReadonlyArray2<'_, f64>, corners: PyReadonlyArray1<'_, i64>,
    sizes: PyReadonlyArray1<'_, i64>, counts: PyReadonlyArray1<'_, i64>,
) -> PyResult<Vec<usize>> {
    let p = pos.as_array();
    let corners = corners.as_slice()?;
    let sizes = sizes.as_slice()?;
    let counts = counts.as_slice()?;
    if p.ncols() != 3 {
        return Err(PyValueError::new_err("Invalid hole coordinates"));
    }
    py.detach(|| {
        let mut holes = Vec::new();
        let mut result = Vec::new();
        let mut ring = 0usize;
        let mut corner = 0usize;
        let point = |id: i64| {
            let i = id as usize;
            p.get((i, 0)).map(|&x| [x, p[(i, 1)], p[(i, 2)]])
                .ok_or("Invalid hole vertex")
        };
        for (face, &count) in counts.iter().enumerate() {
            let next = ring.checked_add(count as usize).filter(|&i| i <= sizes.len());
            let next = next.filter(|_| count > 0).ok_or("Invalid hole counts")?;
            holes.clear();
            let mut max_coord: f64 = 0.0;
            let mut short_hole = false;
            for (i, &size) in sizes[ring..next].iter().enumerate() {
                let end = corner.checked_add(size as usize).filter(|&i| i <= corners.len());
                let end = end.filter(|_| size > 0).ok_or("Invalid hole size")?;
                if count > 2 && i != 0 {
                    short_hole |= size < 3;
                    let (first_id, ids) = corners[corner..end].split_first().ok_or("Empty hole")?;
                    let first = point(*first_id)?;
                    let mut lo = first;
                    let mut hi = first;
                    let mut area = 0.0;
                    let mut prev = first;
                    for p in ids.iter().copied().map(point).chain(std::iter::once(Ok(first))) {
                        let p = p?;
                        area += prev[0] * p[1];
                        area -= p[0] * prev[1];
                        for axis in 0..3 {
                            lo[axis] = lo[axis].min(p[axis]);
                            hi[axis] = hi[axis].max(p[axis]);
                            max_coord = max_coord.max(p[axis].abs());
                        }
                        prev = p;
                    }
                    holes.push(HoleBounds { area: area.abs() / 2.0, lo, hi });
                }
                corner = end;
            }
            ring = next;
            if short_hole {
                result.push(face);
                continue;
            }
            if holes.is_empty() {
                continue;
            }
            let min = holes.iter().map(|h| h.area).fold(f64::INFINITY, f64::min);
            let max = holes.iter().map(|h| h.area).fold(0.0, f64::max);
            if max <= min + 1e-6 {
                continue;
            }
            // In a common axis plane the projection cannot bring either box
            // nearer. Use the same margin as _HolesApart, and leave general
            // or extreme coordinates to the exact test.
            let aligned = max_coord < 1e15 && (0..3).any(|k| {
                let at = holes[0].lo[k];
                holes.iter().all(|h| h.lo[k] == at && h.hi[k] == at)
            });
            let gap = 1e-3 + 1e-5 * max_coord;
            if !aligned || holes.iter().any(|h| holes.iter().any(|outer| {
                outer.area > h.area + 1e-6 && (0..3).all(|k| {
                    outer.lo[k] <= h.hi[k] + gap && outer.hi[k] >= h.lo[k] - gap
                })
            })) {
                result.push(face);
            }
        }
        if ring != sizes.len() || corner != corners.len() {
            return Err("Extra hole data");
        }
        Ok(result)
    }).map_err(PyValueError::new_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_direction_and_first_incidence() {
        let e = [[7, 3, 1], [5, 2, 1], [9, 2, 3]];
        assert_eq!(directed_chain(&e, 2), Ok(Some(vec![2, -1, -3])));
        assert_eq!(directed_chain(&e[..2], 2), Ok(Some(vec![1, -2])));
        assert_eq!(directed_chain(&[e[0]; 2], 1), Ok(Some(vec![-1])));
        assert_eq!(directed_chain(&e, 8), Ok(None));
        assert!(directed_chain(&[[7, 1, 2], [7, 2, 1]], 0).is_err());
        assert!(directed_chain(&[], 1).is_err());
    }

    #[test]
    fn smooth_groups_and_angle_threshold_share_the_same_pairs() {
        use crate::facegeom::{Hypot, V3};
        let n = [(V3(1., 0., 0.), false), (V3(-1., 0., 0.), false),
                 (V3(0., 1., 0.), false), (V3(0., 0., 0.), true)];
        let rule = Smoothing {
            pairs: &[[0, 1], [0, 2], [0, 3], [0, 1], [1, 3]],
            groups: Some(&[false, true, true, true, false]),
            threshold: 1., crease: 0.17,
        };
        for h in [Hypot::Msvc, Hypot::LibCxx, Hypot::LibStdCxx] {
            let result = rule.select(&n, |a, b| Ok(a.dot(*b, h))).ok();
            assert_eq!(result, Some(vec![2, 3]));
        }
    }

    #[test]
    fn boundary_first_use_and_repeated_radial_incidence() {
        let mut edges = vec![Edge::new([1, 2])];
        let mut index = HashMap::from([([1, 2], 0)]);
        let (starts, faces) = add_boundaries(&mut edges, &mut index, edge_key,
            &[2, 1, 0, 2, 1, 2], &[3, 1, 2], &[2, 1]).unwrap();
        assert_eq!(edges.iter().map(|e| e.ends).collect::<Vec<_>>(),
                   [[1, 2], [1, 0], [0, 2], [2, 2]]);
        assert_eq!(starts, [0, 3, 4, 5, 6]);
        assert_eq!(faces, [0, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn invalid_sizes_do_not_form_slices() {
        for sizes in [[3, -2], [1, i64::MAX], [1, 0]] {
            assert!(add_boundaries(&mut vec![], &mut HashMap::new(), edge_key,
                                    &[0], &sizes, &[2]).is_err());
        }
    }
}

/// Shallow dihedrals on letter walls. Caps must stay sharp, and unlike
/// imported smoothing groups opposite normals never form a smooth pair.
#[pyfunction(signature=(loops,pairs,hypot=None,*,qt_vector=None))]
pub(crate) fn glyph_wall_seams(
    py: Python<'_>,
    loops: Vec<Vec<[f32; 3]>>,
    pairs: Vec<[usize; 2]>,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<usize>> {
    use crate::facegeom::{mesh_normal, newell, V3};
    if pairs.iter().flatten().any(|&i| i >= loops.len()) {
        return Err(PyValueError::new_err("invalid glyph adjacency"));
    }
    fn select<N>(
        normals: &[(N, bool)],
        pairs: &[[usize; 2]],
        dot: impl Fn(&N, &N) -> PyResult<f64>,
    ) -> PyResult<Vec<usize>> {
        let mut soft = Vec::new();
        for (k, &[a, b]) in pairs.iter().enumerate() {
            let (u, wall_a) = &normals[a];
            let (v, wall_b) = &normals[b];
            if *wall_a && *wall_b && dot(u, v)? > 0.85 {
                soft.push(k);
            }
        }
        Ok(soft)
    }
    let to_point = |&[x, y, z]: &[f32; 3]| V3(x, y, z);
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| {
            let mut points = Vec::new();
            let normals: Vec<_> = loops
                .iter()
                .map(|row| {
                    points.clear();
                    points.extend(row.iter().map(to_point));
                    let n = mesh_normal(&points, h);
                    (n, n.1.abs() < 0.5)
                })
                .collect();
            select(&normals, &pairs, |a, b| Ok(f64::from(a.dot(*b, h))))
        });
    }
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("expected Qt vector arithmetic"))?;
    let dot = ty.getattr("dotProduct")?;
    let mut normals = Vec::with_capacity(loops.len());
    for row in loops {
        let V3(x, y, z) = if row.len() < 3 {
            V3(0., 0., 0.)
        } else {
            newell(row.iter().map(to_point))
        };
        let v = ty.call1((x, y, z))?;
        let len: f64 = v.call_method0("length")?.extract()?;
        let n = if len < 1e-9 {
            ty.call1((0., 0., 1.))?
        } else {
            v.call_method1("__truediv__", (len,))?
        };
        let wall = n.call_method0("y")?.extract::<f64>()?.abs() < 0.5;
        normals.push((n, wall));
    }
    select(&normals, &pairs, |a, b| dot.call1((a, b))?.extract())
}

/// Whether every paint target belongs to this mesh, by identity only.
/// The lists keep objects live throughout the scan. Never call Python
/// equality, hashing, or any material getter here.
#[pyfunction]
pub fn owns_paint_targets(
    faces: &Bound<'_, pyo3::types::PyList>,
    targets: &Bound<'_, pyo3::types::PyList>,
) -> PyResult<bool> {
    match targets.len() {
        0 => Ok(true),
        1 => {
            let target = targets.get_item(0)?;
            Ok(faces.iter().any(|face| face.is(&target)))
        }
        _ => {
            type IdSet =
                std::collections::HashSet<u64, BuildHasherDefault<crate::weld::CellHasher>>;
            let mut wanted: IdSet = targets.iter().map(|f| f.as_ptr() as u64).collect();
            for f in faces.iter() {
                wanted.remove(&(f.as_ptr() as u64));
                if wanted.is_empty() {
                    break;
                }
            }
            Ok(wanted.is_empty())
        }
    }
}

/// A guard is normally discarded at commit. Keep one packed position per
/// vertex in mesh order and create new QVector3D objects only on rollback.
#[pyfunction]
pub(crate) fn checkpoint_positions<'py>(
    py: Python<'py>,
    vertices: &Bound<'py, pyo3::types::PyList>,
    vector: &Bound<'py, pyo3::types::PyType>,
) -> PyResult<Bound<'py, PyArray2<f32>>> {
    let n = vertices.len();
    let points = checkpoint_rows(py, vertices, vector)?;
    PyArray1::from_vec(py, points).reshape([n, 3])
}

pub(crate) fn checkpoint_rows<'py>(
    py: Python<'py>,
    vertices: &Bound<'py, pyo3::types::PyList>,
    vector: &Bound<'py, pyo3::types::PyType>,
) -> PyResult<Vec<f32>> {
    let mut points = Vec::with_capacity(vertices.len() * 3);
    let position = pyo3::intern!(py, "position");
    let tuple = pyo3::intern!(py, "toTuple");
    for v in vertices.iter() {
        let point = v.getattr(position)?;
        // A script can assign a vector subclass overriding toTuple. The
        // retained snapshot takes a base-class copy before reading it.
        let point = if point.get_type().is(vector) {
            point
        } else {
            vector.call1((point,))?
        };
        let (x, y, z): (f32, f32, f32) = point.call_method0(tuple)?.extract()?;
        points.extend([x, y, z]);
    }
    Ok(points)
}

/// Split by lengths without cumulative overflow. A ring may be empty, a face
/// must have an outer ring, and neither table may leave unclaimed rows.
pub(crate) fn partition_rows<'a, T>(data: &'a [T], sizes: &[i64], minimum: i64) -> Option<Vec<&'a [T]>> {
    let mut rest = data;
    let mut rows = Vec::with_capacity(sizes.len());
    for &size in sizes {
        if size < minimum {
            return None;
        }
        let (head, tail) = rest.split_at_checked(usize::try_from(size).ok()?)?;
        rows.push(head);
        rest = tail;
    }
    rest.is_empty().then_some(rows)
}

/// Deferred positions are exact promoted Qt coordinates. Preserve vertex
/// indices through the same normal, projection, Earcut and 3D area checks
/// as triangulate_faces, without expanding and re-indexing every corner.
#[pyfunction]
pub(crate) fn placement_triangles<'py>(
    py: Python<'py>,
    pos: PyReadonlyArray2<'_, f64>,
    corners: PyReadonlyArray1<'_, i64>,
    ring_sizes: PyReadonlyArray1<'_, i64>,
    ring_counts: PyReadonlyArray1<'_, i64>,
    hypot: &str,
    min_area: f64,
) -> PyResult<Bound<'py, PyArray2<i64>>> {
    let h = crate::hypot_of(hypot)?;
    check_placement_arrays(&pos, &corners, &ring_sizes, &ring_counts)?;
    let xyz = pos.as_slice()?.as_chunks::<3>().0;
    let indices = corners.as_slice()?;
    let sizes = ring_sizes.as_slice()?;
    let counts = ring_counts.as_slice()?;
    let rows = py
        .detach(|| indexed_triangles::<i64>(xyz, indices, sizes, counts, h, min_area))
        .ok_or_else(|| PyValueError::new_err("invalid placement rings"))?;
    crate::flat3(py, rows.into_flattened())
}

/// Both the array API and the immutable drawing cache must reject the same layouts.
pub(crate) fn check_placement_arrays(
    pos: &PyReadonlyArray2<'_, f64>,
    corners: &PyReadonlyArray1<'_, i64>,
    ring_sizes: &PyReadonlyArray1<'_, i64>,
    ring_counts: &PyReadonlyArray1<'_, i64>,
) -> PyResult<()> {
    use numpy::PyUntypedArrayMethods;
    if pos.shape()[1] != 3
        || !pos.is_c_contiguous()
        || !pos.is_aligned()
        || !corners.is_aligned()
        || !ring_sizes.is_aligned()
        || !ring_counts.is_aligned()
        || !corners.is_c_contiguous()
        || !ring_sizes.is_c_contiguous()
        || !ring_counts.is_c_contiguous()
    {
        return Err(PyValueError::new_err(
            "expected packed, aligned placement arrays",
        ));
    }
    Ok(())
}

/// Use the editable bulk copy's edge-first weld, then triangulate only
/// the face portion. Do not write a vertex table back to the host.
#[pyfunction]
#[expect(clippy::too_many_arguments, reason = "PyO3 exposes the weld and triangle parameters directly")]
pub(crate) fn placed_triangle_positions<'py>(
    py: Python<'py>,
    world: PyReadonlyArray2<'_, f32>,
    boundary: usize,
    sizes: Vec<i64>,
    counts: Vec<i64>,
    scale: f64,
    tol2: f64,
    hypot: &str,
    min_area: f64,
) -> PyResult<Option<Bound<'py, numpy::PyArray3<f32>>>> {
    use numpy::PyUntypedArrayMethods;
    if world.shape()[1] != 3
        || !world.is_c_contiguous()
        || !world.is_aligned()
        || boundary > world.shape()[0]
        || !boundary.is_multiple_of(2)
    {
        return Err(PyValueError::new_err("invalid placed vertex stream"));
    }
    let h = crate::hypot_of(hypot)?;
    let points = world.as_slice()?.as_chunks::<3>().0;
    let triangles = py.detach(|| {
        if !weldable(points, scale, tol2)? {
            return Ok(None);
        }
        let (pos, ids, _) = crate::weld::weld(points, scale, tol2, false);
        let indices = indexed_triangles::<u32>(
            &pos, &ids[boundary..], &sizes, &counts, h, min_area,
        ).ok_or("invalid placement rings")?;
        let out: Vec<_> = indices.into_iter()
            .map(|row| row.map(|i| pos[i as usize]))
            .collect();
        Ok::<_, &'static str>(Some(out))
    }).map_err(PyValueError::new_err)?;
    let Some(triangles) = triangles else {
        return Ok(None);
    };
    let n = triangles.len();
    let flat = triangles.into_flattened().into_flattened();
    Ok(Some(PyArray1::from_vec(py, flat).reshape([n, 3, 3])?))
}

pub(crate) fn indexed_triangles<T: From<u32>>(
    xyz: &[[impl Copy + Into<f64>; 3]],
    indices: &[i64],
    sizes: &[i64],
    counts: &[i64],
    h: crate::facegeom::Hypot,
    min_area: f64,
) -> Option<Vec<[T; 3]>> {
    use crate::facegeom::{self, V3};
    let nv = u32::try_from(xyz.len()).ok()?;
    let mut ids = Vec::with_capacity(indices.len());
    for &c in indices {
        let id = u32::try_from(c).ok()?;
        if id >= nv {
            return None;
        }
        ids.push(id);
    }
    let rings = partition_rows(&ids, sizes, 0)?;
    let faces = partition_rows(&rings, counts, 1)?;
    let mut triangles = Vec::with_capacity(faces.len() * 2);
    if !ids.is_empty() {
        let points: Vec<_> = xyz
            .iter()
            .map(|&[x, y, z]| V3(x.into() as f32, y.into() as f32, z.into() as f32))
            .collect();
        for face in faces {
            let outer = face[0].iter().map(|&i| points[i as usize]);
            let normal = facegeom::loop_normal(outer, h);
            let tris = facegeom::triangles(&points, face, normal, h);
            for &triangle in tris.as_slice() {
                if facegeom::retained_triangle(&points, triangle, min_area) {
                    triangles.push(triangle.map(T::from));
                }
            }
        }
    }
    Some(triangles)
}
