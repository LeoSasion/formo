// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Pickable sections of ordinary rows and immutable workbench placements.
//! The vector renderer and the workbench run the same clipping kernels.

use crate::hlr_section::{
    edge_caps, edge_planes, section_triangle_points, triangle_planes, ClipRows, GeometryRows,
};
use crate::placement_snapshot::{drawing_data, Drawing};
use numpy::{PyArray3, PyArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyList, PyTuple};

type Point = [f64; 3];
type Source<const N: usize> = (Vec<[Point; N]>, Vec<usize>);

/// Width zero is one ordinary dictionary. A positive width is the logical
/// size of a placement. Only read the physical PyList, never Python's
/// expanding __iter__. This owns the coordinates before releasing the GIL.
fn source<const N: usize>(
    rows: &Bound<'_, PyList>,
    indices: fn(&Drawing) -> &[[u32; N]],
) -> PyResult<Source<N>> {
    let mut xyz = Vec::with_capacity(rows.len());
    let mut widths = Vec::with_capacity(rows.len());
    let key = pyo3::intern!(rows.py(), "points");
    for item in rows.iter() {
        if let Ok(run) = item.cast_exact::<PyTuple>() {
            let first = run.get_item(0)?;
            let (drawing, shift) = drawing_data(&first)
                .ok_or_else(|| PyValueError::new_err("expected a workbench drawing"))?;
            let picks = indices(drawing);
            if picks.is_empty() || run.len() != 3 {
                return Err(PyValueError::new_err("invalid section placement"));
            }
            widths.push(picks.len());
            xyz.extend(
                picks
                    .iter()
                    .map(|row| row.map(|i| drawing.point(i as usize, shift))),
            );
        } else {
            widths.push(0);
            xyz.push(item.get_item(key)?.extract()?);
        }
    }
    Ok((xyz, widths))
}

/// The clipper emits source indices in order, including duplicates for
/// split triangles. Reuse a placement only if every primitive survived
/// exactly once, in order, with its original coordinates.
fn survivors<'a>(
    widths: &'a [usize],
    sources: &'a [usize],
    changed: &'a [bool],
) -> impl Iterator<Item = (usize, usize, std::ops::Range<usize>, bool)> + 'a {
    let (mut start, mut dst) = (0, 0);
    widths.iter().enumerate().filter_map(move |(slot, &width)| {
        let src = start;
        let first = dst;
        start += width.max(1);
        while dst < sources.len() && sources[dst] < start {
            dst += 1;
        }
        if first == dst {
            return None;
        }
        let span = first..dst;
        let whole = width == span.len()
            && !changed[span.clone()].contains(&true)
            && sources[span.clone()].iter().copied().eq(src..start);
        Some((slot, src, span, whole))
    })
}

// Physical rows and their logical length correction. The coordinate buffer
// holds only patches, with their destinations in the physical list.
// A triangle patch needs its original UV row, an edge needs its cap bits.
type Selection<'py, T> = (Bound<'py, PyList>, Option<usize>, GeometryRows<'py>, Vec<T>);

fn select<'py, const N: usize, T>(
    rows: &Bound<'py, PyList>,
    widths: &[usize],
    source: &[[f64; N]],
    kept: &ClipRows,
    marker: impl Fn(usize, usize) -> T,
) -> PyResult<Selection<'py, T>> {
    let py = rows.py();
    let edges = N == 6;
    let points = kept.flat.as_chunks::<N>().0;
    let changed: Vec<_> = points
        .iter()
        .zip(&kept.rows)
        .map(|(p, &idx)| {
            // Unchanged triangles reuse the original dictionary (array_equal).
            // Edges are copied from the clipped coordinates, even for -0.
            let old = &source[idx];
            p != old || (edges && p.map(f64::to_bits) != old.map(f64::to_bits))
        })
        .collect();
    let mut result = Vec::with_capacity(rows.len().min(kept.rows.len()));
    let mut extra = None;
    let mut patches = ClipRows::default();
    let mut markers = Vec::new();
    for (slot, _, span, whole) in survivors(widths, &kept.rows, &changed) {
        let item = rows.get_item(slot)?;
        if whole {
            *extra.get_or_insert(0) += span.len() - 1;
            result.push(item);
            continue;
        }
        for pos in span {
            if edges || changed[pos] || widths[slot] != 0 {
                let src = kept.rows[pos];
                markers.push(marker(pos, src));
                patches.rows.push(result.len());
                patches.flat.extend(if edges || changed[pos] {
                    points[pos]
                } else {
                    source[src]
                });
            }
            result.push(item.clone());
        }
    }
    Ok((
        PyList::new(py, result)?,
        extra,
        patches.into_python(py, N / 3)?,
        markers,
    ))
}

type Surfaces<'py> = (
    Bound<'py, PyArray3<f64>>,
    Selection<'py, usize>,
    Vec<GeometryRows<'py>>,
);

#[pyfunction]
pub(crate) fn workbench_section_surfaces<'py>(
    rows: &Bound<'py, PyList>,
    planes: Vec<[f64; 4]>,
) -> PyResult<Surfaces<'py>> {
    let py = rows.py();
    let (points, widths) = source(rows, |d| &d.triangles)?;
    let array = section_triangle_points(py, points)?;
    let input = array.readonly();
    let (kept, chords) = triangle_planes(py, &input, planes)?;
    let original = input.as_slice()?.as_chunks::<9>().0;
    let selected = select(rows, &widths, original, &kept, |_, src| src)?;
    drop(input);
    Ok((array, selected, chords))
}

#[pyfunction]
pub(crate) fn workbench_section_strokes<'py>(
    rows: &Bound<'py, PyList>,
    planes: Vec<[f64; 4]>,
) -> PyResult<Selection<'py, u8>> {
    let py = rows.py();
    let (points, widths) = source(rows, |d| &d.edges)?;
    let original = points.as_flattened().as_flattened().as_chunks::<6>().0;
    let kept = edge_planes(py, original, planes)?;
    let lines = kept.flat.as_chunks::<6>().0;
    select(rows, &widths, original, &kept, |pos, src| {
        edge_caps(&lines[pos], &original[src])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_counts_do_not_prove_the_original_rows_survived() {
        // Split the first triangle, lose its neighbor. Retain one plain
        // dictionary, one changed placement and one intact placement.
        let rows = survivors(
            &[2, 0, 1, 2, 1],
            &[0, 0, 2, 3, 4, 5],
            &[false, false, false, true, false, false],
        )
        .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                (0, 0, 0..2, false),
                (1, 2, 2..3, false),
                (2, 3, 3..4, false),
                (3, 4, 4..6, true),
            ]
        );
        assert!(survivors(&[1, 2], &[], &[]).next().is_none());
    }

    #[test]
    fn keep_the_placement_after_a_partial_or_last_changed_span() {
        let rows = survivors(
            &[3, 1, 2, 2],
            &[1, 2, 3, 4, 5, 6, 7],
            &[false, false, false, false, true, false, false],
        )
        .collect::<Vec<_>>();
        assert_eq!(
            rows,
            vec![
                (0, 0, 0..2, false),
                (1, 3, 2..3, true),
                (2, 4, 3..5, false),
                (3, 6, 5..7, true)
            ]
        );
    }
}
