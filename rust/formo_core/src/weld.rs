// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! `core.lazy_mesh.weld` — what `Mesh.bulk_weld` makes of a batch of
//! points on an EMPTY mesh — with a hash map in place of the NumPy sorts:
//! the same cells (`np.round`, ties to even, of the float32 positions ×
//! 10⁴), the same "candidate" cells (a neighbouring cell in the batch),
//! one vertex per lone cell at its first point, and the candidates
//! replayed point by point with the 26-cell probe and Qt's float32
//! squared distance.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;

pub(crate) type Cell = (i64, i64, i64);

pub(crate) fn cell(point: &[f32; 3], scale: f64) -> Cell {
    point.map(|x| (f64::from(x) * scale).round_ties_even() as i64).into()
}

/// On tiny placements a scan can prove the face-first weld is the
/// identity. Even one equal or neighbouring cell needs the full weld.
/// Use the same wrapping cell neighbourhood as the point planner.
pub(crate) fn isolated_corners(points: &[[f32; 3]], scale: f64) -> bool {
    let mut seen = [(0, 0, 0); 8];
    if points.len() > seen.len() {
        return false;
    }
    for (i, p) in points.iter().enumerate() {
        let (x, y, z) = cell(p, scale);
        if seen[..i].iter().any(|&(a, b, c)| {
            x.wrapping_sub(a).unsigned_abs() <= 1
                && y.wrapping_sub(b).unsigned_abs() <= 1
                && z.wrapping_sub(c).unsigned_abs() <= 1
        }) {
            return false;
        }
        seen[i] = (x, y, z);
    }
    true
}

type MotionTargets = (Vec<usize>, Vec<usize>, bool, Vec<(f64, f64, f64)>);

/// Resolve saved positions in current mesh order. Test the planned landing
/// for the defect guard and the real (possibly neighbouring) cell for welding.
/// These are decimal position keys, not the mesh registry's integer cells.
#[pyfunction(signature = (points, saved, decimals, delta=None))]
pub(crate) fn motion_targets(
    py: Python<'_>, points: Vec<[f32; 3]>, saved: Vec<[f32; 3]>,
    decimals: u32, delta: Option<[f32; 3]>,
) -> PyResult<MotionTargets> {
    let scale = crate::segment_faces::decimal_scale(decimals)
        .map_err(|_| PyValueError::new_err("invalid motion rounding"))?;
    Ok(py.detach(|| resolve_targets(&points, &saved, scale, delta)))
}

fn resolve_targets(
    points: &[[f32; 3]], saved: &[[f32; 3]], scale: f64, delta: Option<[f32; 3]>,
) -> MotionTargets {
    use crate::segment_faces::point_key;
    use std::collections::HashSet;

    let source: HashSet<_> = saved.iter().filter_map(|&p| point_key(p, scale)).collect();
    let mut moving = Vec::with_capacity(source.len().min(points.len()));
    let mut nearby = Vec::new();
    let mut positions = Vec::new();
    let Some(d) = delta else {
        for (i, &p) in points.iter().enumerate() {
            if point_key(p, scale).is_some_and(|k| source.contains(&k)) {
                moving.push(i);
            }
        }
        return (moving, nearby, false, positions);
    };
    let shift = |p: &[f32; 3]| point_key(std::array::from_fn(|j| p[j] + d[j]), scale);
    let mut landing = HashSet::with_capacity(source.len());
    positions.reserve(source.len());
    for k in saved.iter().filter_map(shift) {
        if landing.insert(k) {
            positions.push(k.map(|x| f64::from_bits(x) / scale).into());
        }
    }
    let mut occupied = false;
    let mut unexpected = false;
    for (i, p) in points.iter().enumerate() {
        let Some(k) = point_key(*p, scale) else { continue; };
        if source.contains(&k) {
            moving.push(i);
            nearby.push(i);
            unexpected = unexpected || shift(p).is_some_and(|hit| !landing.contains(&hit));
        } else if landing.contains(&k) {
            nearby.push(i);
            occupied = true;
        }
    }
    if !occupied {
        nearby.clear();
    }
    // A saved source may be absent or may match several real vertices.
    // A stationary hit matters only at the destination of a real vertex.
    let joined = (occupied || unexpected) && {
        let actual: HashSet<_> = moving.iter().filter_map(|&i| shift(&points[i])).collect();
        points.iter().filter_map(|&p| point_key(p, scale))
            .any(|k| !source.contains(&k) && actual.contains(&k))
    };
    (moving, nearby, joined, positions)
}

/// The first selected point in each decimal cell. A non-comparable
/// position has no cell and survives independently on every occurrence.
#[pyfunction]
pub(crate) fn first_rounded_points(
    py: Python<'_>, points: Vec<[f32; 3]>, decimals: u32,
) -> PyResult<Vec<usize>> {
    use crate::segment_faces::point_key;
    use std::collections::HashSet;

    let scale = crate::segment_faces::decimal_scale(decimals)
        .map_err(|_| PyValueError::new_err("invalid point rounding"))?;
    Ok(py.detach(|| {
        let mut seen = HashSet::new();
        let mut keep = Vec::new();
        for (i, point) in points.into_iter().enumerate() {
            if point_key(point, scale).is_none_or(|key| seen.insert(key)) {
                keep.push(i);
            }
        }
        keep
    }))
}

type MotionRow = (Option<Cell>, f32, f32, f32, Option<Cell>);

fn checked_cell(p: &[f32; 3], scale: f64) -> Option<Cell> {
    let range = i64::MIN as f64..-(i64::MIN as f64);
    p.iter().all(|&x| range.contains(&(f64::from(x) * scale))).then(|| cell(p, scale))
}

/// Plan the positional part of Mesh.move_vertex for one ordered selection.
/// The host still owns registry order, displaced vertices and object identity.
/// An absent key requests the host's unbounded integer conversion for that
/// position, including its usual error at the point of publication.
#[pyfunction(signature = (points, scale, *, delta=None, mapped=None, offsets=None))]
pub(crate) fn motion_plan(
    py: Python<'_>, points: Vec<[f32; 3]>, scale: f64,
    delta: Option<[f32; 3]>, mapped: Option<Vec<[f32; 3]>>, offsets: Option<Vec<[f32; 3]>>,
) -> PyResult<Vec<MotionRow>> {
    if !(scale > 0.0 && scale.is_finite()) {
        return Err(pyo3::exceptions::PyValueError::new_err("Invalid cell scale"));
    }
    let per_vertex = offsets.is_some();
    let targets = match (&delta, mapped.as_deref(), offsets.as_deref()) {
        (Some(_), None, None) => &[][..],
        (None, Some(rows), None) | (None, None, Some(rows)) if rows.len() == points.len() => rows,
        _ => return Err(pyo3::exceptions::PyValueError::new_err(
            "Expected translation or mapped rows")),
    };
    Ok(py.detach(|| {
        points.iter().enumerate().map(|(i, p)| {
            // Rotation and scale have always moved by a *delta*. Setting
            // the absolute target changes the low bits after cancellation.
            let d = delta.unwrap_or_else(|| if per_vertex {
                targets[i]
            } else {
                std::array::from_fn(|j| targets[i][j] - p[j])
            });
            let q = std::array::from_fn(|j| p[j] + d[j]);
            (checked_cell(p, scale), q[0], q[1], q[2], checked_cell(&q, scale))
        }).collect()
    }))
}

/// Multiply-and-rotate over the cell's three integers: these maps hold a few
/// million small keys and are never walked, so their order cannot reach the
/// result. The standard hasher was half the weld (#1092). A file crafted to
/// collide would only open slowly.
#[derive(Default)]
pub(crate) struct CellHasher(u64);

impl Hasher for CellHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_i64(b as i64);
        }
    }
    fn write_i64(&mut self, v: i64) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}

type CellMap<V> = HashMap<Cell, V, BuildHasherDefault<CellHasher>>;

fn axis_key(value: f64) -> i64 {
    (value + 0.).to_bits() as i64
}

fn plane_cell(p: [f32; 3], tol: f64) -> PyResult<[f64; 3]> {
    let cell = p.map(|x| (f64::from(x) / tol).floor());
    for x in cell {
        if x.is_nan() {
            return Err(PyValueError::new_err("cannot convert float NaN to integer"));
        }
        if x.is_infinite() {
            return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
        }
    }
    Ok(cell)
}

// The original grid has arbitrary-precision integer keys. A neighbour
// that no floor of a binary64 value can represent cannot be occupied.
fn around(value: f64) -> impl Iterator<Item = i64> {
    [-1., 0., 1.].into_iter().filter_map(move |d| {
        let q = value + d;
        (q - value == d).then(|| axis_key(q))
    })
}

fn snap_rows(
    vertices: &[[f32; 3]], corners: &[[f32; 3]], tol: f64,
    length: impl Fn([f32; 3]) -> PyResult<f32>,
) -> PyResult<Vec<(usize, usize)>> {
    let mut grid: CellMap<Vec<usize>> =
        CellMap::with_capacity_and_hasher(vertices.len(), Default::default());
    for (i, &v) in vertices.iter().enumerate() {
        let [x, y, z] = plane_cell(v, tol)?.map(axis_key);
        grid.entry((x, y, z)).or_default().push(i);
    }
    let mut out = Vec::new();
    for (row, &p) in corners.iter().enumerate() {
        let [cx, cy, cz] = plane_cell(p, tol)?;
        let mut dist = tol;
        // Keep the last match at the smallest distance, in cell order
        // first and insertion order within a cell.
        let mut best = None;
        for x in around(cx) {
            for y in around(cy) {
                for z in around(cz) {
                    if let Some(ids) = grid.get(&(x, y, z)) {
                        for &i in ids {
                            let v = vertices[i];
                            let d = if v == p {
                                0.
                            } else {
                                f64::from(length(std::array::from_fn(|j| v[j] - p[j]))?)
                            };
                            if d <= dist {
                                dist = d;
                                best = Some(i);
                            }
                        }
                    }
                }
            }
        }
        if let Some(i) = best {
            // Projection already made an independent vector. Preserve even
            // the sign of zero if the original vertex differs from it.
            if vertices[i].map(f32::to_bits) != p.map(f32::to_bits) {
                out.push((row, i));
            }
        }
    }
    Ok(out)
}

/// Associate projected loop corners with selected vertices, before splitting.
/// Make Faces uses a floor grid and a nearest-point rule, unlike mesh welding.
#[pyfunction(signature = (vertices, corners, tolerance, hypot, *, qt_vector=None))]
pub(crate) fn plane_corner_updates(
    py: Python<'_>, vertices: Vec<[f32; 3]>, corners: Vec<[f32; 3]>,
    tolerance: f64, hypot: Option<&str>, qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<(usize, usize)>> {
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err(PyValueError::new_err("Expected a positive finite tolerance"));
    }
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| snap_rows(&vertices, &corners, tolerance, |v| {
            Ok(crate::facegeom::hypot3(v, h))
        }));
    }
    // Without a calibrated length formula, only the nonzero vector
    // lengths come from Qt. Grid traversal and selection stay here.
    let vector = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    snap_rows(&vertices, &corners, tolerance, |[x, y, z]| {
        vector.call1((x, y, z))?.call_method0("length")?.extract()
    })
}

// Keep the first accepted input point, not an equivalence class: a point
// rejected as a duplicate must not exclude a later point on its far side.
fn select_cuts(
    rows: &[[f32; 3]],
    tolerance: f64,
    length: impl Fn([f32; 3]) -> PyResult<f32>,
) -> PyResult<Vec<usize>> {
    let mut prior = vec![rows[0], rows[1]];
    let mut out = Vec::new();
    let close = |p: [f32; 3], q: [f32; 3]| -> PyResult<bool> {
        let d: [f32; 3] = std::array::from_fn(|i| p[i] - q[i]);
        // Wide bound, leaving the actual weld threshold to Qt arithmetic.
        if tolerance >= f64::from(f32::MIN_POSITIVE.sqrt())
            && d.iter().any(|x| f64::from(x.abs()) > 2. * tolerance)
        {
            return Ok(false);
        }
        Ok(f64::from(length(d)?) <= tolerance)
    };
    'each: for (i, &p) in rows[2..].iter().enumerate() {
        for &q in &prior {
            if close(p, q)? {
                continue 'each;
            }
        }
        prior.push(p);
        out.push(i);
    }
    Ok(out)
}

/// Original point IDs minus endpoint coincidences and previous cuts.
/// Python owns the stable ordering by projected distance and live objects.
#[pyfunction(signature=(rows,tolerance,hypot,*,qt_vector=None))]
pub(crate) fn cut_indices(
    py: Python<'_>,
    rows: Vec<f32>,
    tolerance: f64,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<usize>> {
    let (xyz, tail) = rows.as_chunks::<3>();
    if xyz.len() < 2 || !tail.is_empty() {
        return Err(PyValueError::new_err(
            "expected two endpoints followed by xyz points",
        ));
    }
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(PyValueError::new_err(
            "Expected a positive finite tolerance",
        ));
    }
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return py.detach(|| select_cuts(xyz, tolerance, |d| Ok(crate::facegeom::hypot3(d, h))));
    }
    let vector = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    select_cuts(xyz, tolerance, |[x, y, z]| {
        vector.call1((x, y, z))?.call_method0("length")?.extract()
    })
}

fn cell_block((x, y, z): Cell) -> (Cell, u8) {
    let slot = (x & 1) | ((y & 1) << 1) | ((z & 1) << 2);
    ((x >> 1, y >> 1, z >> 1), 1 << slot)
}

/// A 3×3×3 neighbourhood intersects at most eight 2×2×2 blocks. Each
/// block's occupied-cell mask makes the lookup exact, including across zero.
pub(crate) fn candidate_mask(cells: &[Cell], held: &[Cell], wrap: bool) -> Vec<bool> {
    occupied_cells::<true>(cells, held, wrap)
}

// Welded points can interact with each other. A read-only query can only
// hit an existing cell, never another query from its batch.
fn occupied_cells<const WELD: bool>(cells: &[Cell], held: &[Cell], wrap: bool) -> Vec<bool> {
    let capacity = if WELD { cells.len() } else { held.len() };
    let mut blocks: CellMap<(u8, u8)> = CellMap::with_capacity_and_hasher(capacity, Default::default());
    if WELD {
        for &cell in cells {
            let (block, bit) = cell_block(cell);
            blocks.entry(block).or_default().0 |= bit;
        }
    }
    // Adjacent import tiles usually share only a border. Older cells beyond
    // the current batch's one-cell halo cannot participate in a probe.
    let halo = (!held.is_empty() && !wrap && !cells.is_empty()).then(|| {
        let (mut lo, mut hi) = (cells[0], cells[0]);
        for &(x, y, z) in cells {
            lo = (lo.0.min(x), lo.1.min(y), lo.2.min(z));
            hi = (hi.0.max(x), hi.1.max(y), hi.2.max(z));
        }
        (lo.0.saturating_sub(1)..=hi.0.saturating_add(1),
         lo.1.saturating_sub(1)..=hi.1.saturating_add(1),
         lo.2.saturating_sub(1)..=hi.2.saturating_add(1))
    });
    // A direct hit in the old mesh counts as a candidate as well.
    for &cell in held {
        if halo.as_ref().is_some_and(|(x, y, z)| {
            !(x.contains(&cell.0) && y.contains(&cell.1) && z.contains(&cell.2))
        }) {
            continue;
        }
        let (block, bit) = cell_block(cell);
        let mask = blocks.entry(block).or_default();
        mask.0 |= bit;
        mask.1 |= bit;
    }
    let adjacent = |axis: i64, lower: u8, upper: u8| {
        if axis & 1 == 0 {
            let prev = if wrap { axis.wrapping_sub(1) } else { axis.saturating_sub(1) };
            (prev >> 1, upper)
        } else {
            let next = if wrap { axis.wrapping_add(1) } else { axis.saturating_add(1) };
            (next >> 1, lower)
        }
    };
    cells.iter().map(|&cell| {
        let (block, bit) = cell_block(cell);
        let (all, old) = if WELD { blocks[&block] } else { blocks.get(&block).copied().unwrap_or_default() };
        if all & !bit != 0 || old & bit != 0 {
            return true;
        }
        let xs = [(block.0, 0xff), adjacent(cell.0, 0x55, 0xaa)];
        let ys = [(block.1, 0xff), adjacent(cell.1, 0x33, 0xcc)];
        let zs = [(block.2, 0xff), adjacent(cell.2, 0x0f, 0xf0)];
        (1..8).any(|axes| {
            let (x, mx) = xs[axes & 1];
            let (y, my) = ys[(axes >> 1) & 1];
            let (z, mz) = zs[axes >> 2];
            blocks.get(&(x, y, z)).is_some_and(|&(mask, _)| mask & mx & my & mz != 0)
        })
    }).collect()
}

/// Return possible matches in input order, not anchor identities. Negative
/// hints are valid for this read of the registry only. None means that
/// scanning the registry could cost more than direct neighbourhood probes
/// or that an unbounded key needs the host's integer lookup.
#[pyfunction]
pub(crate) fn registered_rows(
    py: Python<'_>,
    points: Vec<[f32; 3]>,
    registry: &Bound<'_, pyo3::types::PyDict>,
    scale: f64,
) -> PyResult<Option<Vec<usize>>> {
    use pyo3::exceptions::PyTypeError;
    if !(scale > 0. && scale.is_finite()) {
        return Err(PyValueError::new_err("invalid weld scale"));
    }
    if registry.len() > points.len().saturating_mul(27) {
        return Ok(None);
    }
    let mut held = Vec::with_capacity(registry.len());
    for (key, _) in registry.iter() {
        match key.extract::<Cell>() {
            Ok(cell) => held.push(cell),
            Err(e)
                if e.is_instance_of::<PyOverflowError>(py)
                    || e.is_instance_of::<PyTypeError>(py)
                    || e.is_instance_of::<PyValueError>(py) =>
            {
                return Ok(None)
            }
            Err(e) => return Err(e),
        }
    }
    Ok(py.detach(move || {
        let cells = points
            .iter()
            .map(|p| checked_cell(p, scale))
            .collect::<Option<Vec<_>>>()?;
        let mask = occupied_cells::<false>(&cells, &held, false);
        Some(
            mask.into_iter()
                .enumerate()
                .filter_map(|(i, possible)| possible.then_some(i))
                .collect(),
        )
    }))
}

fn candidates(cells: &[Cell]) -> Vec<bool> {
    // The original point planner probes with wrapping_add. Editable meshes
    // instead use Python's unbounded cell neighbours at the i64 limits.
    candidate_mask(cells, &[], true)
}

/// Cells and first point indices in insertion order, then point -> cell.
pub(crate) fn group_cells(
    keys: impl ExactSizeIterator<Item = Cell>,
) -> (Vec<Cell>, Vec<usize>, Vec<usize>) {
    let n = keys.len();
    let mut index: CellMap<usize> = CellMap::with_capacity_and_hasher(n, Default::default());
    let mut cells = Vec::new();
    let mut first = Vec::new();
    let mut point_cell = Vec::with_capacity(n);
    for (i, c) in keys.enumerate() {
        let k = *index.entry(c).or_insert_with(|| {
            cells.push(c);
            first.push(i);
            cells.len() - 1
        });
        point_cell.push(k);
    }
    (cells, first, point_cell)
}

/// ``(vertex positions as float32, point → vertex, the point each vertex
/// was made at)``. Bulk meshes put isolated cells first. Sequential meshes
/// assign every vertex its index on first use, as Mesh.vertex does.
pub fn weld(
    pos: &[[f32; 3]],
    scale: f64,
    tol2: f64,
    sequential: bool,
) -> (Vec<[f32; 3]>, Vec<i64>, Vec<i64>) {
    let n = pos.len();
    let (cells, first, point_cell) = group_cells(pos.iter().map(|p| cell(p, scale)));
    let nu = cells.len();
    let candidate = candidates(&cells);
    // Without neighbouring cells, first cell use is exactly vertex order
    // for both bulk and sequential meshes. Reuse the already assigned IDs.
    if !candidate.contains(&true) {
        let vertices = first.iter().map(|&i| pos[i]).collect();
        let ids = point_cell.into_iter().map(|i| i as i64).collect();
        let origins = first.into_iter().map(|i| i as i64).collect();
        return (vertices, ids, origins);
    }
    let mut vpos: Vec<[f32; 3]> = Vec::new();
    let mut origin: Vec<i64> = Vec::new();
    let mut cell_vid = vec![-1i64; nu];
    if !sequential {
        for u in 0..nu {
            if !candidate[u] {
                cell_vid[u] = vpos.len() as i64;
                vpos.push(pos[first[u]]);
                origin.push(first[u] as i64);
            }
        }
    }
    let mut ids = vec![0i64; n];
    // Candidate points, replayed in input order. A lone cell cannot be
    // reached by any of these neighbour probes.
    let mut registry: CellMap<usize> = CellMap::default();
    for i in 0..n {
        let u = point_cell[i];
        if !candidate[u] {
            if cell_vid[u] < 0 {
                cell_vid[u] = vpos.len() as i64;
                vpos.push(pos[i]);
                origin.push(i as i64);
            }
            ids[i] = cell_vid[u];
            continue;
        }
        let k = cells[u];
        let vid = match registry.get(&k) {
            Some(&v) => v,
            None => {
                let p = pos[i];
                let mut hit: Option<usize> = None;
                'near: for dx in -1..=1i64 {
                    for dy in -1..=1i64 {
                        for dz in -1..=1i64 {
                            if dx == 0 && dy == 0 && dz == 0 {
                                continue;
                            }
                            let adjacent = (k.0.wrapping_add(dx), k.1.wrapping_add(dy),
                                            k.2.wrapping_add(dz));
                            if let Some(&nb) = registry.get(&adjacent) {
                                let q = vpos[nb];
                                let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
                                let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                                if (l2 as f64) < tol2 {
                                    hit = Some(nb);
                                    break 'near;
                                }
                            }
                        }
                    }
                }
                match hit {
                    Some(v) => v,
                    None => {
                        let v = vpos.len();
                        vpos.push(p);
                        origin.push(i as i64);
                        registry.insert(k, v);
                        v
                    }
                }
            }
        };
        ids[i] = vid as i64;
    }
    (vpos, ids, origin)
}

/// Exact float32 value lookup for edge flags. A miss must probe the
/// completed mesh registry; it cannot reuse an earlier per-corner weld.
pub(crate) struct ExactPositions(CellMap<i64>);

impl ExactPositions {
    fn key(point: [f32; 3]) -> Option<Cell> {
        // Python tuple equality treats signed zeros as equal, and the
        // stored and requested coordinates are distinct float objects.
        if point.iter().any(|x| x.is_nan()) {
            return None;
        }
        Some(point.map(|x| if x == 0.0 { 0 } else { i64::from(x.to_bits()) }).into())
    }

    pub(crate) fn new(vertices: &[[f32; 3]]) -> Self {
        let mut ids = CellMap::with_capacity_and_hasher(vertices.len(), Default::default());
        for (i, &v) in vertices.iter().enumerate() {
            if let Some(k) = Self::key(v) {
                ids.insert(k, i as i64);
            }
        }
        Self(ids)
    }

    pub(crate) fn id(&self, point: [f32; 3]) -> i64 {
        Self::key(point).and_then(|key| self.0.get(&key)).copied().unwrap_or(-1)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn isolated_short_loops_exclude_every_weld_candidate() {
        let origin = [0., -0., 0.];
        for x in -3_i32..=3 {
            for y in -3_i32..=3 {
                for z in -3_i32..=3 {
                    let p = [x as f32, y as f32, z as f32];
                    let pair = [origin, p];
                    let disjoint = x.abs().max(y.abs()).max(z.abs()) > 1;
                    assert_eq!(super::isolated_corners(&pair, 1.), disjoint);
                    if disjoint {
                        let (_, ids, _) = super::weld(&pair, 1., 1., true);
                        assert_eq!(ids, [0, 1]);
                    }
                }
            }
        }
        let cells = std::array::from_fn::<_, 9, _>(|i| [i as f32 * 2., 0., 0.]);
        assert!(super::isolated_corners(&cells[..8], 1.));
        assert!(!super::isolated_corners(&cells, 1.));
        assert!(!super::isolated_corners(&[origin, [0.5, 0., 0.]], 1.));
        assert!(!super::isolated_corners(&[origin, [1.49, 0., 0.]], 1.));
        assert!(super::isolated_corners(&[origin, [1.5, 0., 0.]], 1.));
    }

    use super::*;
    use std::collections::HashSet;

    #[test]
    fn moving_source_key_can_match_different_landings() {
        let p = |x| [x, 0., 0.];
        let rows = [3., 0.000049, 0., 1.0001, 3.].map(p);
        let saved = [p(0.), p(2.)];
        let delta = Some(p(1.000049));
        let (moving, nearby, joined, landing) = resolve_targets(&rows, &saved, 1e4, delta);
        assert_eq!(moving, [1, 2]);
        assert_eq!(nearby, [0, 1, 2, 4]);
        assert!(joined);
        assert_eq!(landing, [(1., 0., 0.), (3., 0., 0.)]);
        let (moving, nearby, joined, _) = resolve_targets(&rows[..2], &saved, 1e4, delta);
        assert_eq!(moving, [1]);
        assert_eq!(nearby, [0, 1]);
        assert!(!joined);
        let (moving, nearby, joined, landing) = resolve_targets(&rows, &saved, 1e4, None);
        assert_eq!(moving, [1, 2]);
        assert!(nearby.is_empty() && !joined && landing.is_empty());
    }

    #[test]
    fn plane_point_neighbours_are_exact_beyond_i64() {
        assert_eq!(around(0.).collect::<Vec<_>>(), vec![axis_key(-1.), axis_key(0.), axis_key(1.)]);
        assert_eq!(around(1e24).collect::<Vec<_>>(), vec![axis_key(1e24)]);
        let limit = 2_f64.powi(53);
        assert_eq!(around(limit).collect::<Vec<_>>(), vec![axis_key(limit - 1.), axis_key(limit)]);
        assert_eq!(around(-limit).collect::<Vec<_>>(), vec![axis_key(-limit), axis_key(-limit + 1.)]);
        assert_eq!(axis_key(-0.), axis_key(0.));
    }

    #[test]
    fn motion_keys_do_not_saturate_or_alias_invalid_coordinates() {
        let low: f32 = 922_337_180_385_280.;
        let high = low.next_up();
        assert!(checked_cell(&[0., low, -low], 1e4).is_some());
        for x in [high, -high, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(checked_cell(&[x, 0., 0.], 1e4), None);
        }
        assert_eq!(checked_cell(&[-0., 0.03125, -0.09375], 1e4), Some((0, 312, -938)));
        assert_eq!(checked_cell(&[-1., 0., 1.], -(i64::MIN as f64)), None);
        assert_eq!(checked_cell(&[-1., 0., 0.], -(i64::MIN as f64)), Some((i64::MIN, 0, 0)));
    }

    #[test]
    fn endpoint_lookup_keeps_the_last_match_and_normalizes_signed_zero() {
        let points = ExactPositions::new(&[
            [-0., 1., 0.], [0., 1., -0.], [f32::INFINITY, 0., 3.], [f32::NAN, 1., 2.],
        ]);
        assert_eq!(points.id([-0., 1., 0.]), 1);
        assert_eq!(points.id([0., 1., -0.]), 1);
        assert_eq!(points.id([f32::INFINITY, 0., 3.]), 2);
        assert_eq!(points.id([f32::NAN, 1., 2.]), -1);
        assert_eq!(points.id([f32::from_bits(1), 1., 0.]), -1);
    }

    #[test]
    fn editable_cells_keep_first_indices_and_probe_the_previous_batch() {
        let pts = [(8, 0, 1), (1, -5, 9), (8, 0, 1), (3, -7, 42), (9, 1, 1)];
        let (cells, first, inverse) = group_cells(pts.into_iter());
        assert_eq!(first, [0, 1, 3, 4]);
        assert_eq!(inverse, [0, 1, 0, 2, 3]);
        let held = [(0, -4, 10), (81, 0, -5)];
        assert_eq!(candidate_mask(&cells, &held, false), [true, true, false, true]);
        assert_eq!(candidate_mask(&cells, &[(3, -7, 42)], false), [true, false, true, true]);
    }

    #[test]
    fn unbounded_cell_neighbours_do_not_cross_the_i64_limits() {
        let ends = [(i64::MIN, 2, 3), (i64::MAX, 2, 3)];
        assert_eq!(candidate_mask(&ends, &[], false), [false, false]);
        assert_eq!(candidate_mask(&ends[..1], &ends[1..], false), [false]);
        assert_eq!(candidate_mask(&ends, &[(i64::MAX - 1, 2, 3)], false), [false, true]);
        let corner = [(i64::MIN + 1, 1, 4), (i64::MAX, 3, 2)];
        assert_eq!(candidate_mask(&ends, &corner, false), [true, true]);
        assert!(candidate_mask(&[], &corner, false).is_empty());
    }

    #[test]
    fn probes_at_extreme_cell_keys_match_release_arithmetic() {
        let pts = [[1e20, 0., 0.], [1e20, 0.00006, 0.]];
        let (_, ids, origins) = weld(&pts, 1e4, 1e-8, true);
        assert_eq!(ids, [0, 0]);
        assert_eq!(origins, [0]);
    }

    #[test]
    fn first_use_order_interleaves_neighbour_and_isolated_cells() {
        let pts = [
            [0., 0., 0.],
            [2., 0., 0.],
            [0.00006, 0., 0.],
            [0.00012, 0., 0.],
            [2., 0., 0.],
        ];
        let (bulk, ids, origins) = weld(&pts, 1e4, 1e-8, false);
        assert_eq!(bulk, [pts[1], pts[0], pts[3]]);
        assert_eq!(origins, [1, 0, 3]);
        assert_eq!(ids, [1, 0, 1, 2, 0]);
        let (ordered, ids, origins) = weld(&pts, 1e4, 1e-8, true);
        assert_eq!(ordered, [pts[0], pts[1], pts[3]]);
        assert_eq!(origins, [0, 1, 3]);
        assert_eq!(ids, [0, 1, 0, 2, 1]);
    }

    #[test]
    fn block_masks_find_exact_neighbours() {
        let mut cells = vec![(i64::MIN, 0, 0), (i64::MAX, 0, 0)];
        for x in -8..9i64 {
            for y in -7..8i64 {
                for z in -6..7i64 {
                    if (x * 71 + y * 13 + z * 37).rem_euclid(61) < 7 {
                        cells.push((x, y, z));
                    }
                }
            }
        }
        cells.extend((-20..20i64).map(|i| (100 + i * 3, i * 4, i * 7)));
        let set: HashSet<_> = cells.iter().copied().collect();
        let got = candidates(&cells);
        for ((x, y, z), found) in cells.into_iter().zip(got) {
            let expected = (-1..=1i64).any(|dx| (-1..=1i64).any(|dy| (-1..=1i64).any(|dz| {
                (dx != 0 || dy != 0 || dz != 0) && set.contains(&(
                    x.wrapping_add(dx), y.wrapping_add(dy), z.wrapping_add(dz)))
            })));
            assert_eq!(found, expected, "{x}, {y}, {z}");
        }
    }
}

type SurveyRows<'py> = (
    Bound<'py, numpy::PyArray2<f64>>,
    Bound<'py, numpy::PyArray1<usize>>,
    [f64; 3],
    [f64; 3],
);

/// Measure a layer before welding. Keep projected survey coordinates in f64
/// until the importer has a single origin for the whole drawing. A segment
/// starting at i always ends at i+1, never at the start of the next run.
#[pyfunction]
pub(crate) fn survey_runs<'py>(
    py: Python<'py>,
    mut points: Vec<[f64; 3]>,
    sizes: Vec<i64>,
    scale: f64,
) -> PyResult<SurveyRows<'py>> {
    let n = sizes
        .iter()
        .try_fold(0usize, |n, &s| n.checked_add(usize::try_from(s).ok()?));
    if n != Some(points.len()) {
        return Err(PyValueError::new_err("expected complete XYZ runs"));
    }
    let (positions, starts, low, high) = py.detach(move || {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for p in &mut points {
            for i in 0..3 {
                p[i] *= scale;
                if p[i] < low[i] {
                    low[i] = p[i];
                }
                if p[i] > high[i] {
                    high[i] = p[i];
                }
            }
        }
        let mut base = 0;
        let mut starts = Vec::with_capacity(points.len().saturating_sub(sizes.len()));
        for length in sizes {
            let count = length as usize;
            starts.extend(base..base + count.saturating_sub(1));
            base += count;
        }
        (points.into_flattened(), starts, low, high)
    });
    Ok((
        crate::flat3(py, positions)?,
        numpy::PyArray1::from_vec(py, starts),
        low,
        high,
    ))
}

// X outermost, Z innermost. Index 13 is the exact cell, already
// searched by the caller. An earlier match wins even if another is closer.
const NEIGHBOURS: [[usize; 3]; 26] = {
    let mut order = [[0; 3]; 26];
    let mut i = 0;
    while i < 26 {
        let p = if i < 13 { i } else { i + 1 };
        order[i] = [p / 9, p / 3 % 3, p % 3];
        i += 1;
    }
    order
};

/// Probe the editable registry directly, in the same order as bulk welding.
/// Never cache this mapping: moving the same vertex can displace a neighbour.
/// Python's integers cover cells beyond the range of packed model files.
#[pyfunction]
pub(crate) fn probe_neighbour<'py>(
    registry: &Bound<'py, PyAny>,
    x: &Bound<'py, PyAny>,
    y: &Bound<'py, PyAny>,
    z: &Bound<'py, PyAny>,
    position: &Bound<'py, PyAny>,
    tol2: f64,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    use pyo3::types::PyDict;
    let xs = [x.add(-1)?, x.clone(), x.add(1)?];
    let ys = [y.add(-1)?, y.clone(), y.add(1)?];
    let zs = [z.add(-1)?, z.clone(), z.add(1)?];
    let dict = registry.cast_exact::<PyDict>().ok();
    for [i, j, k] in NEIGHBOURS {
        let key = (&xs[i], &ys[j], &zs[k]);
        let vertex = if let Some(d) = dict {
            let Some(found) = d.get_item(key)? else {
                continue;
            };
            found
        } else {
            registry.call_method1("get", (key,))?
        };
        if !vertex.is_none()
            && vertex
                .getattr("position")?
                .sub(position)?
                .call_method0("lengthSquared")?
                .lt(tol2)?
        {
            return Ok(Some(vertex));
        }
    }
    Ok(None)
}

#[test]
fn probe_order_matches_nested_loops() {
    let mut expected = Vec::new();
    for i in 0..=2 {
        for j in 0..=2 {
            for k in 0..=2 {
                if [i, j, k] != [1, 1, 1] {
                    expected.push([i, j, k]);
                }
            }
        }
    }
    assert_eq!(NEIGHBOURS.as_slice(), expected);
}
