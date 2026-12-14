// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use crate::facegeom::{self, Hypot, V3};
use crate::parity::{self, Tris};
use numpy::{PyReadonlyArray1, PyReadonlyArray2};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyList;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

type Point = [f64; 3];
type Probe = (usize, [f32; 3], [f32; 3]);
type Rays = [Point; 7];

fn component_root(parents: &mut [usize], mut row: usize) -> usize {
    while parents[row] != row {
        parents[row] = parents[parents[row]];
        row = parents[row];
    }
    row
}

type FaceIncidence = (Vec<isize>, Vec<usize>, Vec<usize>);

/// First live incident face per edge, minimum row per component, and faces
/// whose incident edge lists all have at least three entries. Scoped callers
/// already have component labels and only need the last result.
#[pyfunction]
pub fn face_incidence(
    faces: &Bound<'_, PyList>, edge_faces: &Bound<'_, PyList>, label_components: bool,
) -> PyResult<FaceIncidence> {
    // Mesh faces use object identity. Keep the Python lists borrowed through
    // the pass, so every key is the identity of a live object.
    let rows: HashMap<_, _> = faces.iter().enumerate().map(|(i, face)| (face.as_ptr(), i)).collect();
    let mut marks = vec![0u8; faces.len()];
    let mut parents: Vec<_> = if label_components { (0..faces.len()).collect() } else { Vec::new() };
    let mut first_rows = Vec::new();
    if label_components {
        first_rows.reserve(edge_faces.len());
    }
    for incident in edge_faces.iter() {
        let incident = incident.cast::<PyList>()?;
        let mark = if incident.len() < 3 { 1 } else { 2 };
        let mut first = None;
        for face in incident.iter() {
            let Some(&row) = rows.get(&face.as_ptr()) else { continue; };
            marks[row] |= mark;
            if !label_components {
                continue;
            }
            if let Some(other) = first {
                let a = component_root(&mut parents, other);
                let b = component_root(&mut parents, row);
                parents[a.max(b)] = a.min(b);
            } else {
                first = Some(row);
            }
        }
        if label_components {
            first_rows.push(first.map_or_else(|| if incident.is_empty() { -2 } else { -1 }, |row| row as isize));
        }
    }
    let labels = (0..parents.len()).map(|row| component_root(&mut parents, row)).collect();
    let partitions = marks.into_iter().enumerate().filter_map(|(i, mark)| (mark == 2).then_some(i)).collect();
    Ok((first_rows, labels, partitions))
}

type Walks = HashMap<(usize, usize, usize), (usize, i64)>;

fn add_walk(uses: &mut Walks, component: usize, reversed: bool, vertices: &[usize]) {
    let Some(&last) = vertices.last() else {
        return;
    };
    let turn = if reversed { -1 } else { 1 };
    let mut prev = last;
    for &cur in vertices {
        let (key, way) = if prev < cur {
            ((component, prev, cur), turn)
        } else {
            ((component, cur, prev), -turn)
        };
        let entry = uses.entry(key).or_default();
        entry.0 += 1;
        entry.1 += way;
        prev = cur;
    }
}

/// Only two equal directions count as a conflict. Boundaries and edges
/// with three or more incident faces are diagnosed separately.
#[pyfunction]
pub fn winding_conflicts(loops: Vec<Vec<usize>>) -> usize {
    let mut uses = Walks::new();
    for ring in &loops {
        add_walk(&mut uses, 0, false, ring);
    }
    uses.into_values()
        .filter(|&(n, dir)| n == 2 && dir != 0)
        .count()
}

/// Components with any loop segment other than two opposite walks.
#[pyfunction]
pub fn incoherent_shell_components(
    py: Python<'_>, loops: Vec<(usize, bool, Vec<usize>)>,
) -> Vec<usize> {
    py.detach(|| {
        let mut uses = Walks::new();
        for (component, reversed, vertices) in loops {
            add_walk(&mut uses, component, reversed, &vertices);
        }
        let bad: HashSet<_> = uses.into_iter().filter_map(|((c, _, _), walks)| {
            (walks != (2, 0)).then_some(c)
        }).collect();
        bad.into_iter().collect()
    })
}

#[derive(Clone, Default)]
struct Component {
    a: Vec<Point>,
    e1: Vec<Point>,
    e2: Vec<Point>,
    face: Vec<i64>,
}

/// A separate ray index for each edge-connected volume in the orientation pass.
#[pyclass(frozen)]
pub struct OrientationTris {
    component: Vec<usize>,
    triangles: Vec<Option<Tris>>,
}

#[pymethods]
impl OrientationTris {
    #[new]
    fn new(
        py: Python<'_>, a: PyReadonlyArray2<'_, f64>, e1: PyReadonlyArray2<'_, f64>,
        e2: PyReadonlyArray2<'_, f64>, face: PyReadonlyArray1<'_, i64>, component: Vec<usize>,
    ) -> PyResult<Self> {
        let (a, e1, e2, face) = (a.as_array(), e1.as_array(), e2.as_array(), face.as_array());
        if a.dim() != (face.len(), 3) || e1.dim() != a.dim() || e2.dim() != a.dim()
            || component.iter().any(|&c| c >= component.len())
            || face.iter().any(|&f| f < 0 || f as usize >= component.len())
        {
            return Err(PyValueError::new_err("invalid orientation triangle rows or components"));
        }
        let triangles = py.detach(|| {
            let mut groups = vec![Component::default(); component.len()];
            for (row, &face) in face.iter().enumerate() {
                let g = &mut groups[component[face as usize]];
                g.a.push([a[[row, 0]], a[[row, 1]], a[[row, 2]]]);
                g.e1.push([e1[[row, 0]], e1[[row, 1]], e1[[row, 2]]]);
                g.e2.push([e2[[row, 0]], e2[[row, 1]], e2[[row, 2]]]);
                g.face.push(face);
            }
            groups.into_par_iter().map(|g| {
                (!g.face.is_empty()).then(|| Tris::new(g.a, g.e1, g.e2, g.face))
            }).collect()
        });
        Ok(Self { component, triangles })
    }

    /// Probe front and, only if needed, back, in the supplied face order.
    /// Each batch starts at the beginning of the same seeded CPython stream.
    #[pyo3(signature = (probes, boundary, random_words, spread, hypot=None, qt_rays=None, *, batches=None))]
    fn classify(
        &self, py: Python<'_>, probes: Vec<Probe>, boundary: PyReadonlyArray1<'_, bool>,
        random_words: &[u8], spread: f64, hypot: Option<&str>, qt_rays: Option<Py<PyAny>>,
        batches: Option<Vec<usize>>,
    ) -> PyResult<Vec<Option<&'static str>>> {
        let boundary = boundary.as_slice()?;
        let batches = batches.unwrap_or_else(|| vec![probes.len()]);
        let longest = batches.iter().copied().max().unwrap_or(0);
        if boundary.len() != self.component.len()
            || probes.iter().any(|p| p.0 >= boundary.len())
            || batches.iter().copied().try_fold(0usize, usize::checked_add) != Some(probes.len())
            || longest.checked_mul(192) != Some(random_words.len())
        {
            return Err(PyValueError::new_err("invalid orientation probes, mask or random stream"));
        }
        if let Some(name) = hypot {
            let h = super::hypot_of(name)?;
            py.detach(|| self.classify_rows(&probes, &batches, boundary, random_words, Some(h),
                |n, draws| Ok(parity::jittered_rays(n, draws, spread, h))))
        } else if let Some(qt_rays) = qt_rays {
            self.classify_rows(&probes, &batches, boundary, random_words, None, |V3(x, y, z), draws| {
                qt_rays.call1(py, ([x, y, z], draws))?.extract(py)
            })
        } else {
            Err(PyValueError::new_err("expected a Qt ray builder or a hypot formula"))
        }
    }
}

impl OrientationTris {
    fn classify_rows(
        &self, probes: &[Probe], batches: &[usize], boundary: &[bool], words: &[u8], h: Option<Hypot>,
        mut make_rays: impl FnMut(V3, [f64; 12]) -> PyResult<Rays>,
    ) -> PyResult<Vec<Option<&'static str>>> {
        let masks = if boundary.iter().all(|&f| f) {
            Vec::new()
        } else {
            self.triangles.iter().map(|t| t.as_ref().map(|t| t.face_mask(boundary))).collect()
        };
        let mut stack = Vec::with_capacity(64);
        let mut states = Vec::with_capacity(probes.len());
        let mut remaining = probes;
        for &size in batches {
            let (part, rest) = remaining.split_at(size);
            remaining = rest;
            let mut stream = words.chunks_exact(8);
            // CPython random() takes the top 27 and 26 bits of two consecutive
            // words. randbytes() supplies those same words in little-endian order.
            let mut draws = || std::array::from_fn(|_| {
                let bytes = stream.next().unwrap();
                let hi = (u32::from_le_bytes(bytes[..4].try_into().unwrap()) >> 5) as u64;
                let lo = (u32::from_le_bytes(bytes[4..].try_into().unwrap()) >> 6) as u64;
                ((hi << 26) | lo) as f64 * (1.0 / 9_007_199_254_740_992.0)
            });
            for &(face, normal, origin) in part {
                let [x, y, z] = normal;
                let n = V3(x, y, z);
                if h.map_or(normal == [0.0; 3], |h| (facegeom::length(n, h) as f64) < 1e-9) {
                    states.push(None);
                    continue;
                }
                let group = self.component[face];
                let mut outside = |n| -> PyResult<Option<bool>> {
                    let d = draws();
                    let Some(t) = &self.triangles[group] else { return Ok(Some(true)); };
                    let rays = make_rays(n, d)?;
                    Ok(t.outside_with_stack(origin.map(f64::from), &rays,
                        masks.get(group).and_then(Option::as_deref), Some(face as i64), &mut stack))
                };
                states.push(match outside(n)? {
                    Some(true) => Some("outward"),
                    None => None,
                    Some(false) => match outside(V3(-x, -y, -z))? {
                        Some(true) => Some("inward"),
                        Some(false) => Some("interior"),
                        None => None,
                    },
                });
            }
        }
        Ok(states)
    }
}
