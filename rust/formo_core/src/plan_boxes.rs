// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounds within one drawing plan. Coordinates stay fixed during planning.
//! Insertions, removals and replacements change membership, not cached bounds.
use pyo3::class::{PyTraverseError, PyVisit};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyList, PyTuple};
use std::collections::hash_map::{Entry, HashMap};

type Bounds = [f64; 6];

/// Only exact float triples are numeric input. Do not coerce a subclass or
/// custom sequence before the host has performed its comparisons.
fn outer_bounds(rows: &Bound<'_, PyTuple>) -> Option<Bounds> {
    let point = |row: Bound<'_, PyAny>| -> Option<[f64; 3]> {
        let row = row.cast_exact::<PyTuple>().ok()?;
        if row.len() != 3 {
            return None;
        }
        let mut xyz = [0.; 3];
        for (c, value) in xyz.iter_mut().zip(row.iter()) {
            *c = value.cast_exact::<PyFloat>().ok()?.value();
        }
        Some(xyz)
    };
    let mut points = rows.iter();
    let mut span = [point(points.next()?)?; 2];
    for p in points {
        crate::include_position(&mut span, point(p)?);
    }
    span.as_flattened().try_into().ok()
}

fn intersects(b: &Bounds, w: &Bounds) -> bool {
    b[3] >= w[0] && b[0] <= w[3] && b[4] >= w[1] && b[1] <= w[4] && b[5] >= w[2] && b[2] <= w[5]
}

#[pyclass]
pub(crate) struct PlanBoxes {
    // A removed piece can be followed by a new allocation at its address.
    // Keep the owning object with its bounds until this plan ends.
    table: HashMap<usize, (Py<PyAny>, Bounds)>,
    // Querying consecutive segments usually preserves a long prefix
    // of the simulated list. Check the live identity at each position.
    ordered: Vec<(usize, Bounds)>,
}

#[pymethods]
impl PlanBoxes {
    #[new]
    fn new(items: Vec<Py<PyAny>>, boxes: Vec<Bounds>) -> PyResult<Self> {
        if items.len() != boxes.len() {
            return Err(PyValueError::new_err("expected one box per object"));
        }
        let table = items
            .into_iter()
            .zip(boxes)
            .map(|(it, b)| (it.as_ptr() as usize, (it, b)))
            .collect();
        Ok(Self {
            table,
            ordered: Vec::new(),
        })
    }

    /// Fill the index directly. Read the same outer coordinates in the same
    /// order as the editing host. Later insertions still go through pick.
    #[staticmethod]
    fn capture(
        items: Vec<Py<PyAny>>,
        owner: &Bound<'_, PyAny>,
        standard: &Bound<'_, PyAny>,
        read: &Bound<'_, PyAny>,
        custom: &Bound<'_, PyAny>,
    ) -> PyResult<Py<Self>> {
        let py = owner.py();
        let name = pyo3::intern!(py, "_box");
        let mut boxes = Vec::with_capacity(items.len());
        let mut pending = Vec::new();
        for item in &items {
            // A descriptor or a point reader can replace the next lookup.
            let compute = owner.getattr(name)?;
            let other = if compute.is(standard) {
                let outer = read.call1((item,))?;
                if outer.is_none() {
                    boxes.push([0.; 6]);
                    continue;
                }
                let rows = outer.get_item(1)?;
                if let Some(bounds) = outer_bounds(rows.cast::<PyTuple>()?) {
                    boxes.push(bounds);
                    continue;
                }
                custom.call1((rows,))?
            } else {
                compute.call1((item,))?
            };
            // Originally all _box calls preceded any Python scalar conversion.
            pending.push((boxes.len(), other));
            boxes.push([0.; 6]);
        }
        if pending.is_empty() {
            return Py::new(py, Self::new(items, boxes)?);
        }
        // Custom bounds can own the data used by a later conversion. Keep
        // all of them alive and let the constructor annotate its own errors.
        let rows = PyList::new(py, boxes)?;
        for (i, row) in pending {
            rows.set_item(i, row)?;
        }
        Ok(py
            .get_type::<Self>()
            .call1((items, rows))?
            .cast_into::<Self>()?
            .unbind())
    }

    /// Return the occurrences in the current list, in that order. New
    /// objects get one Python call on first use, independent of list length.
    fn pick<'py>(
        &mut self,
        items: &Bound<'py, PyList>,
        window: Bounds,
        compute: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyList>> {
        let out = PyList::empty(items.py());
        for (i, item) in items.iter().enumerate() {
            let key = item.as_ptr() as usize;
            let slot = self.ordered.get(i);
            let bounds = if let Some((_id, bounds)) = slot.filter(|(id, _)| *id == key) {
                bounds
            } else {
                let row = match self.table.entry(key) {
                    Entry::Occupied(known) => known.into_mut(),
                    Entry::Vacant(new) => {
                        let bounds = compute.call1((&item,))?.extract::<Bounds>()?;
                        new.insert((item.clone().unbind(), bounds))
                    }
                };
                if i == self.ordered.len() {
                    self.ordered.push((key, row.1));
                } else {
                    self.ordered[i] = (key, row.1);
                }
                &row.1
            };
            if intersects(bounds, &window) {
                out.append(item)?;
            }
        }
        Ok(out)
    }
    fn __traverse__(&self, visit: PyVisit<'_>) -> Result<(), PyTraverseError> {
        for (item, _) in self.table.values() {
            visit.call(item)?;
        }
        Ok(())
    }
    fn __clear__(&mut self) {
        self.ordered.clear();
        self.table.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::intersects;
    #[test]
    fn bounds_include_contact_and_reject_nan() {
        let mut p = [1., 1., 1., 5., 2., 4.];
        let w = [0., 0., 0., 1., 1., 1.];
        assert!(intersects(&p, &w));
        p[3] = f64::NAN;
        assert!(!intersects(&p, &w));
    }
}

/// Join the original and added faces on the same plane. The union is
/// tested with a margin first. Then each box needs either some interior
/// overlap or two flat spans per axis. Equal depth is checked separately
/// from the faces themselves, never inferred from these boxes.
#[pyclass(frozen)]
pub(crate) struct MergeBoxes {
    boxes: Vec<Bounds>,
    low: [f64; 3],
    high: [f64; 3],
    tol: f64,
}

fn merge_overlap(a: &Bounds, b: &Bounds, tol: f64) -> bool {
    (0..3).all(|i| {
        a[i] < b[i + 3] - tol && b[i] < a[i + 3] - tol
            || (a[i + 3] - a[i]).abs() < tol && (b[i + 3] - b[i]).abs() < tol
    })
}

#[pymethods]
impl MergeBoxes {
    #[new]
    fn new(boxes: Vec<Bounds>, tol: f64) -> Self {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for b in &boxes {
            for i in 0..3 {
                low[i] = low[i].min(b[i]);
                high[i] = high[i].max(b[i + 3]);
            }
        }
        Self {
            boxes,
            low,
            high,
            tol,
        }
    }

    fn candidates(&self, window: Bounds) -> Vec<usize> {
        let tol = self.tol;
        if !(0..3).all(|i| window[i] <= self.high[i] + tol && self.low[i] <= window[i + 3] + tol) {
            return vec![];
        }
        self.boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| merge_overlap(&window, b, tol))
            .map(|(i, _)| i)
            .collect()
    }
}

#[cfg(test)]
mod merge_tests {
    use super::MergeBoxes;

    #[test]
    fn flat_boxes_still_require_the_union_to_reach_the_query() {
        let flat = [0., 0., 0., 1., 1., 0.];
        let high = [0., 0., 12., 1., 1., 12.];
        let beside = [1., 0., 0., 2., 1., 0.];
        let far = MergeBoxes::new(vec![high], 1e-4);
        assert!(far.candidates(flat).is_empty());
        let q = MergeBoxes::new(vec![high, flat, beside, flat], 1e-4);
        assert_eq!(q.candidates(flat), vec![0, 1, 3]);
    }
}
