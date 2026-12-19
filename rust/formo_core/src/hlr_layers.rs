// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Stable first-use order for unclassified section rows and DXF line classes.

use numpy::{PyArray1, PyReadonlyArray1, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;

/// Names are Python keys, including in documents containing lone surrogates.
fn label(ids: &Bound<'_, PyDict>, tag: &Bound<'_, PyAny>) -> PyResult<usize> {
    if let Some(value) = ids.get_item(tag)? {
        return value.extract();
    }
    let key = ids.len();
    ids.set_item(tag, key)?;
    Ok(key)
}

type LayerRows<'py> = (Option<Bound<'py, PyArray1<usize>>>, Vec<usize>);

/// Stable layer blocks in first-seen order. None means that the input
/// already has that order. Python's dictionary retains key equality.
#[pyfunction]
pub(crate) fn stable_layer_rows<'py>(
    py: Python<'py>,
    tags: PyReadonlyArray1<'py, Py<PyAny>>,
) -> PyResult<LayerRows<'py>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let ids = PyDict::new(py);
    let mut previous_ptr = std::ptr::null_mut();
    let mut previous = 0;
    let mut reordered = false;

    for (row, tag) in tags.as_array().iter().enumerate() {
        let ptr = tag.as_ptr();
        let group = if ptr == previous_ptr {
            previous
        } else {
            let group = label(&ids, tag.bind(py))?;
            if group == groups.len() {
                groups.push(Vec::new());
            }
            group
        };
        reordered |= group < previous;
        groups[group].push(row);
        previous = group;
        previous_ptr = ptr;
    }

    let mut offsets = Vec::with_capacity(groups.len() + 1);
    offsets.push(0);
    for group in &groups {
        offsets.push(offsets.last().unwrap() + group.len());
    }
    let order = reordered.then(|| PyArray1::from_vec(py, groups.into_iter().flatten().collect()));
    Ok((order, offsets))
}

/// The first two groups always exist. Subsequent groups are ordered by
/// the first visible occurrence of each layer and line class together.
fn groups(kinds: &[i64], labels: &[i64]) -> Option<Vec<Vec<i64>>> {
    if kinds.len() != labels.len() {
        return None;
    }
    let mut out = vec![Vec::new(), Vec::new()];
    let mut slots = std::collections::HashMap::new();
    for (row, (&kind, &label)) in kinds.iter().zip(labels).enumerate() {
        let slot = match kind {
            2 if label < 0 => 0,
            3 => 1,
            _ => {
                let class = if matches!(kind, 1 | 2) { kind } else { 0 };
                *slots.entry((label.max(0), class)).or_insert_with(|| {
                    out.push(Vec::new());
                    out.len() - 1
                })
            }
        };
        out[slot].push(row as i64);
    }
    Some(out)
}

/// Group by layer and line class. Reserve zero for the view itself so
/// that its plain edges and edges with missing tags stay in one group.
#[pyfunction]
pub(crate) fn dxf_layer_rows<'py>(
    py: Python<'py>,
    kinds: PyReadonlyArray1<'py, i64>,
    tags: PyReadonlyArray1<'py, Py<PyAny>>,
    view: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyArray1<i64>>>> {
    if !kinds.is_aligned() || !tags.is_aligned() || kinds.len() != tags.len() {
        return Err(PyValueError::new_err(
            "expected matching aligned DXF row arrays",
        ));
    }
    let kinds = kinds.as_slice()?;
    let ids = PyDict::new(py);
    ids.set_item(view, 0)?;
    let mut previous_ptr = std::ptr::null_mut();
    let mut previous = -1;
    let mut labels = Vec::with_capacity(kinds.len());
    for (&kind, tag) in kinds.iter().zip(tags.as_array().iter()) {
        if kind == 3 {
            labels.push(-1);
            continue;
        }
        if tag.as_ptr() != previous_ptr {
            let name = tag.bind(py);
            previous = if name.is_truthy()? {
                label(&ids, name)? as i64
            } else {
                -1
            };
            previous_ptr = tag.as_ptr();
        }
        labels.push(previous);
    }
    let ordered =
        groups(kinds, &labels).ok_or_else(|| PyValueError::new_err("inconsistent DXF rows"))?;
    Ok(ordered
        .into_iter()
        .map(|rows| PyArray1::from_vec(py, rows))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_and_mismatched_columns() {
        assert_eq!(groups(&[], &[]), Some(vec![vec![], vec![]]));
        assert!(groups(&[1], &[]).is_none());
        assert!(groups(&[], &[2]).is_none());
    }

    #[test]
    fn view_cuts_are_separate_from_cuts_tagged_with_the_view_name() {
        let rows = groups(&[2, 2, 0, 1, 0, 3, 2, 2], &[-1, 0, -1, 1, 0, 1, 1, -1]);
        assert_eq!(
            rows,
            Some(vec![
                vec![0, 7],
                vec![5],
                vec![1],
                vec![2, 4],
                vec![3],
                vec![6]
            ])
        );
    }

    #[test]
    fn first_use_order_and_sparse_keys() {
        let rows = groups(&[0, 1, 9, 0, 3, 1], &[i64::MAX, 9, i64::MAX, 3, 9, 9]);
        assert_eq!(
            rows,
            Some(vec![vec![], vec![4], vec![0, 2], vec![1, 5], vec![3]])
        );
    }
}
