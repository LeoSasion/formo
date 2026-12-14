// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Geometry retained during one edit for active layer assignment (#1366).
//! Mesh vertices are f32. Foreign providers may supply f64 positions,
//! which must not be narrowed before rounding or geometric containment.

use crate::instances::PlaceBvh;
use crate::segment_faces::{point_key, segment, Key, Segment};
use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::collections::HashSet;

type Xyz = [f64; 3];

const SCALE: f64 = 1e4;
const TOL: f64 = 1e-3;
const END_MARGIN: f64 = 1e-9;

fn sub(a: Xyz, b: Xyz) -> Xyz {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Xyz, b: Xyz) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn on_segment(p: Xyz, a: Xyz, b: Xyz) -> bool {
    let ab = sub(b, a);
    let ap = sub(p, a);
    let size = dot(ab, ab);
    if size < TOL * TOL {
        return dot(ap, ap) < TOL * TOL;
    }
    let t = dot(ap, ab) / size;
    if !(-END_MARGIN..=1.0 + END_MARGIN).contains(&t) {
        return false;
    }
    let error = sub(p, std::array::from_fn(|i| a[i] + ab[i] * t));
    dot(error, error) < TOL * TOL
}

fn decimal_bin(x: f64) -> u64 {
    // At and above 2^39 the adjacent f64 spacing is larger than 1e-4.
    // Exactly 2^39 is an integer and cannot round towards its closer neighbour.
    if x.abs() >= (1u64 << 39) as f64 {
        return x.to_bits();
    }
    let scaled = x * SCALE;
    let mut bin = scaled.round_ties_even();
    // Only a represented half can have rounded across the boundary.
    // A fused residual distinguishes a true tie from either neighbour.
    if (scaled - bin).abs() == 0.5 {
        let residual = x.mul_add(SCALE, -scaled);
        if residual > 0.0 {
            bin = scaled.ceil();
        } else if residual < 0.0 {
            bin = scaled.floor();
        }
    }
    (bin / SCALE + 0.).to_bits()
}

fn key(p: Xyz) -> Option<Key> {
    let single = p.map(|x| x as f32);
    if single.map(f64::from) == p {
        // Reuse the erase cascade's exact bins. Convert back so an
        // externally supplied position can match the same mesh vertex.
        return point_key(single, SCALE).map(|k| k.map(|x| (f64::from_bits(x) / SCALE).to_bits()));
    }
    if p.iter().any(|x| x.is_nan()) {
        return None;
    }
    Some(p.map(decimal_bin))
}

fn pairs(ring: &[Xyz]) -> impl Iterator<Item = Option<Segment>> + '_ {
    let mut prev = ring.last().and_then(|&point| key(point));
    ring.iter().map(move |&point| {
        let current = key(point);
        let pair = segment(prev, current);
        prev = current;
        pair
    })
}

/// Separate the two kinds of evidence for an old edge. Rounded endpoint
/// pairs alone establish that a line is not new. Only geometric containment
/// can pass an old layer on to an untagged piece of a split edge.
#[pyclass(frozen)]
pub struct LayerSegments {
    lines: Vec<[Xyz; 2]>,
    index: PlaceBvh,
    line_keys: HashSet<Segment>,
    face_keys: HashSet<Segment>,
}

#[pymethods]
impl LayerSegments {
    #[new]
    fn new(py: Python<'_>, lines: Vec<[Xyz; 2]>, rings: Vec<Vec<Xyz>>) -> PyResult<Self> {
        if lines.len() > u32::MAX as usize {
            return Err(PyValueError::new_err("too many layer segments"));
        }
        Ok(py.detach(|| {
            let mut line_keys = HashSet::with_capacity(lines.len());
            let boxes = lines.iter().enumerate().map(|(i, &[a, b])| {
                if let Some(pair) = segment(key(a), key(b)) {
                    line_keys.insert(pair);
                }
                // The projection tolerance is relative to the length. The
                // BVH adds its own rounding margin to every node.
                let pad = sub(b, a).map(|d| TOL + d.abs() * END_MARGIN);
                let lo = std::array::from_fn(|j| a[j].min(b[j]) - pad[j]);
                let hi = std::array::from_fn(|j| a[j].max(b[j]) + pad[j]);
                (i, lo, hi)
            });
            let index = PlaceBvh::from_boxes(boxes);
            let face_keys = rings
                .iter()
                .flat_map(|ring| pairs(ring).flatten())
                .collect();
            Self {
                lines,
                index,
                line_keys,
                face_keys,
            }
        }))
    }

    /// Exact pair present, source rows sharing a rounded endpoint, and
    /// interior candidates. Only the last group still needs the host's
    /// decimal line key. Keep every possible source to detect disagreement.
    fn sources(&self, p: Xyz, q: Xyz) -> (bool, Vec<usize>, Vec<usize>) {
        let keys = [key(p), key(q)];
        let known = segment(keys[0], keys[1]).is_some_and(|k| self.line_keys.contains(&k));
        let mut shared = Vec::new();
        let mut interior = Vec::new();
        self.index.visit(
            |lo, hi| {
                (0..3).all(|j| lo[j] <= p[j] && p[j] <= hi[j] && lo[j] <= q[j] && q[j] <= hi[j])
            },
            |i| {
                let [a, b] = self.lines[i];
                if on_segment(p, a, b) && on_segment(q, a, b) {
                    if self.lines[i].iter().any(|&v| keys.contains(&key(v))) {
                        shared.push(i);
                    } else {
                        interior.push(i);
                    }
                }
                true
            },
        );
        shared.sort_unstable();
        interior.sort_unstable();
        (known, shared, interior)
    }

    /// Whether any edge has an old pair and whether the entire boundary
    /// (holes included) is made up of old face boundaries.
    fn boundary(&self, rings: Vec<Vec<Xyz>>) -> (bool, bool) {
        let mut old = false;
        let mut covered = true;
        for key in rings.iter().flat_map(|ring| pairs(ring)) {
            old |= key.is_some_and(|k| self.line_keys.contains(&k));
            covered &= key.is_some_and(|k| self.face_keys.contains(&k));
            if old && !covered {
                break;
            }
        }
        (old, covered)
    }
}

/// Match the quotient of Python's float // operator, including decimal
/// cell sizes such as 0.1 where floor(1 / step) gives a different bin.
fn bucket(x: f64, step: f64) -> f64 {
    let rem = x % step;
    let q = (x - rem) / step - if rem < 0. { 1. } else { 0. };
    let base = q.floor();
    if q - base > 0.5 {
        base + 1.
    } else {
        base
    }
}

/// The old triangle grid only visits triangles whose bounding boxes
/// touch the probe's cell. Find the same rows without materialising all
/// the cells or copying the triangle coordinates out to Python.
#[pyclass(frozen)]
pub struct LayerCoverage {
    boxes: Vec<(Xyz, Xyz)>,
    index: PlaceBvh,
    #[pyo3(get)]
    longest_squared: f64,
}

#[pymethods]
impl LayerCoverage {
    #[new]
    fn new(
        py: Python<'_>,
        points: PyReadonlyArray2<'_, f32>,
        triangles: PyReadonlyArray2<'_, u32>,
        extra: Vec<[Xyz; 3]>,
    ) -> PyResult<Self> {
        if points.shape()[1] != 3 || triangles.shape()[1] != 3 {
            return Err(PyValueError::new_err(
                "expected xyz points and triangle triples",
            ));
        }
        if !points.is_c_contiguous()
            || !triangles.is_c_contiguous()
            || !points.is_aligned()
            || !triangles.is_aligned()
        {
            return Err(PyValueError::new_err("expected packed, aligned rows"));
        }
        let points = points.as_slice()?.as_chunks::<3>().0;
        let triangles = triangles.as_slice()?.as_chunks::<3>().0;
        let count = extra.len().saturating_add(triangles.len());
        if count > u32::MAX as usize {
            return Err(PyValueError::new_err("too many layer triangles"));
        }
        py.detach(|| {
            let mut longest_squared = 0f64;
            let mut boxes = Vec::with_capacity(count);
            let mut add = |tri: [Xyz; 3]| {
                if !tri.iter().flatten().all(|x| x.is_finite()) {
                    return Err("non-finite triangle coordinate");
                }
                let mut lo = tri[2];
                let mut hi = tri[2];
                let mut previous = tri[2];
                for p in tri {
                    let d = sub(p, previous);
                    longest_squared = longest_squared.max(dot(d, d));
                    for j in 0..3 {
                        lo[j] = lo[j].min(p[j]);
                        hi[j] = hi[j].max(p[j]);
                    }
                    previous = p;
                }
                boxes.push((lo, hi));
                Ok(())
            };
            for tri in extra {
                add(tri)?;
            }
            let xyz = |i: u32| {
                points
                    .get(i as usize)
                    .map(|p| p.map(f64::from))
                    .ok_or("invalid point index")
            };
            for &[a, b, c] in triangles {
                add([xyz(a)?, xyz(b)?, xyz(c)?])?;
            }
            let index =
                PlaceBvh::from_boxes(boxes.iter().enumerate().map(|(i, &(lo, hi))| (i, lo, hi)));
            Ok::<_, &str>(Self {
                boxes,
                index,
                longest_squared,
            })
        })
        .map_err(PyValueError::new_err)
    }

    fn candidates(&self, probe: Xyz, cell: f64) -> PyResult<Vec<usize>> {
        if !cell.is_finite() || cell <= 0. || probe.iter().any(|v| !v.is_finite()) {
            return Err(PyValueError::new_err("invalid layer probe or cell"));
        }
        let key = probe.map(|v| bucket(v, cell));
        let mut result = Vec::new();
        self.index.visit(
            |lo, hi| (0..3).all(|k| lo[k] <= probe[k] + cell && probe[k] - cell <= hi[k]),
            |i| {
                let (lo, hi) = self.boxes[i];
                if (0..3).all(|k| bucket(lo[k], cell) <= key[k] && key[k] <= bucket(hi[k], cell)) {
                    result.push(i);
                }
                true
            },
        );
        result.sort_unstable();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::{bucket, key, on_segment};

    #[test]
    fn round_without_narrowing() {
        assert_eq!(key([0.00005, -0.00005, -0.]), key([0.0001, -0.0001, 0.]));
        assert_ne!(key([0.00005; 3]), key([0.; 3]));
        assert_eq!(key([0.03125, -0.09375, -0.]), key([0.0312, -0.0938, 0.]));
        let x = (1u64 << 39) as f64;
        assert_ne!(key([x; 3]), key([x.next_up(); 3]));
        assert_eq!(key([f64::NAN; 3]), None);
    }

    #[test]
    fn signed_and_decimal_bins() {
        assert_eq!(bucket(1., 0.1), 9.);
        assert_eq!(bucket(-1., 0.1), -10.);
        assert_eq!(bucket(-0., 3.), 0.);
        assert_eq!(bucket(-f64::from_bits(1), 0.01), -1.);
    }

    #[test]
    fn short_segment_and_end_margin() {
        assert!(on_segment([0.0009, 0., 0.], [0.; 3], [0.0001, 0., 0.]));
        assert!(!on_segment([0.001, 0., 0.], [0.; 3], [0.0001, 0., 0.]));
        assert!(on_segment([0.5, 0., 0.], [-1e9, 0., 0.], [0.; 3]));
        assert!(!on_segment([2., 0., 0.], [-1e9, 0., 0.], [0.; 3]));
    }
}
