// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.
//! Ordered membership, import changes and folder links. Object references and
//! indices live only for this operation. The document owns the lists.
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList, PyString, PyType};
use std::hash::BuildHasherDefault;

type IdentityHash = BuildHasherDefault<crate::weld::CellHasher>;
type Ids = std::collections::HashSet<u64, IdentityHash>;

/// First layer of a given name wins, exactly as in Scene.layer. Retain
/// Python string keys so even lone surrogates compare without transcoding.
fn layer_table(
    py: Python<'_>,
    layers: Vec<(Py<PyString>, bool, bool)>,
) -> PyResult<Bound<'_, PyDict>> {
    let states = PyDict::new(py);
    for (name, shown, lock) in layers {
        if !states.contains(name.bind(py))? {
            states.set_item(name, (shown, lock))?;
        }
    }
    Ok(states)
}

/// Visibility (bit 0) and ordinary pickability (bit 1) of one active
/// mesh. Scene owns the edit stack and supplies its effective default
/// layer. Keep the public, unmodified layer name on each entity.
#[pyfunction]
pub(crate) fn mesh_display_flags<'py>(
    py: Python<'py>,
    layers: Vec<(Py<PyString>, bool, bool)>,
    rows: Vec<(Py<PyString>, bool, bool)>,
    default_layer: &Bound<'py, PyString>,
    inherited: &Bound<'py, PyString>,
) -> PyResult<Vec<u8>> {
    let table = layer_table(py, layers)?;
    let default = if inherited.is_empty()? {
        default_layer
    } else {
        inherited
    };
    rows.into_iter()
        .map(|(name, omitted, seam)| {
            if omitted {
                return Ok(0);
            }
            let name = name.bind(py);
            let tag = if name.is_empty()? || name.as_any().eq(default_layer)? {
                default
            } else {
                name
            };
            let (shown, lock) = match table.get_item(tag)? {
                Some(state) => state.extract::<(bool, bool)>()?,
                None => (true, false),
            };
            Ok(if !shown {
                0
            } else if lock || seam {
                1
            } else {
                3
            })
        })
        .collect()
}

/// Input tuples keep each group, its owner lock and its own hide flag together.
#[pyfunction]
pub(crate) fn rename_permissions(
    py: Python<'_>,
    layers: Vec<(Py<PyString>, bool, bool)>,
    groups: Vec<(Py<PyString>, bool, bool, bool)>,
) -> PyResult<Vec<bool>> {
    let states = layer_table(py, layers)?;
    groups
        .into_iter()
        .map(|(tag, obj, owner, hide)| {
            if obj || owner {
                return Ok(false);
            }
            let Some(state) = states.get_item(tag)? else {
                return Ok(true);
            };
            let (shown, lock) = state.extract::<(bool, bool)>()?;
            Ok(!lock && (shown || hide))
        })
        .collect()
}

/// Only use identity for types that compare by identity. Extension-supplied
/// lists and objects with Python equality keep their normal list operations.
fn identities<'py>(
    rows: impl Iterator<Item = Bound<'py, PyAny>>,
    py: Python<'py>,
) -> PyResult<Option<Vec<u64>>> {
    let object = py.get_type::<PyAny>();
    let eq = object.getattr("__eq__")?;
    let hash = object.getattr("__hash__")?;
    let mut previous = std::ptr::null_mut();
    let mut out = Vec::with_capacity(rows.size_hint().0);
    for item in rows {
        let ty = item.get_type();
        if ty.as_ptr() != previous {
            if !ty.get_type().is(&py.get_type::<PyType>())
                || !ty.getattr("__eq__")?.is(&eq)
                || !ty.getattr("__hash__")?.is(&hash)
            {
                return Ok(None);
            }
            previous = ty.as_ptr();
        }
        out.push(item.as_ptr() as u64);
    }
    Ok(Some(out))
}

/// Report every occurrence when a key is missing entirely. Do not use a
/// set difference to produce the output: duplicates and order both matter.
fn missing(source: &[u64], other: &[u64]) -> Vec<usize> {
    // Imports normally append a suffix. Shared prefixes cannot be missing.
    if other.starts_with(source) {
        return Vec::new();
    }
    let skip = if source.starts_with(other) {
        other.len()
    } else {
        0
    };
    let known: Ids = other.iter().copied().collect();
    source
        .iter()
        .enumerate()
        .skip(skip)
        .filter_map(|(i, key)| (!known.contains(key)).then_some(i))
        .collect()
}

#[pyfunction]
pub(crate) fn import_changes<'py>(
    py: Python<'py>,
    before: &Bound<'py, PyList>,
    now: &Bound<'py, PyAny>,
) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyList>)> {
    let added = PyList::empty(py);
    let removed = PyList::empty(py);
    if let Ok(list) = now.cast_exact::<PyList>() {
        // Most imports append the first group and retain one existing layer.
        // Plain lists need no per-type equality inspection for these two cases.
        if before.is_exact_instance_of::<PyList>() {
            if before.is_empty() {
                return Ok((list.get_slice(0, list.len()), removed));
            }
            if before.len() == 1 && list.len() == 1 && before.get_item(0)?.is(&list.get_item(0)?) {
                return Ok((added, removed));
            }
        }
        if let Some(keys) = identities(before.iter().chain(list.iter()), py)? {
            let (old, new) = keys.split_at(before.len());
            for i in missing(new, old) {
                added.append(list.get_item(i)?)?;
            }
            for i in missing(old, new) {
                removed.append((i, before.get_item(i)?))?;
            }
            return Ok((added, removed));
        }
    }
    for item in now.try_iter()? {
        let item = item?;
        if !before.contains(&item)? {
            added.append(item)?;
        }
    }
    for (i, item) in before.iter().enumerate() {
        if !now.contains(&item)? {
            removed.append((i, item))?;
        }
    }
    Ok((added, removed))
}

#[test]
fn repeated_references_follow_list_membership() {
    assert_eq!(missing(&[3, 1, 3, 4, 5], &[1, 2, 1, 5]), vec![0, 2, 3]);
    assert!(missing(&[1, 1, 3], &[3, 1]).is_empty());
}

/// Existing rows retain their indices; new rows start just past the input.
/// A removal consumes the first remaining occurrence. An insertion checks
/// the whole remaining list, including rows not yet copied into the output.
fn revision(items: &[u64], remove: &[u64], add: &[u64], positions: &[usize]) -> Vec<usize> {
    let mut counts = std::collections::HashMap::<u64, usize, IdentityHash>::default();
    counts.reserve(remove.len());
    for &k in remove {
        *counts.entry(k).or_insert(0) += 1;
    }
    let mut kept = Vec::with_capacity(items.len());
    let capacity = if add.is_empty() {
        0
    } else {
        items.len().saturating_sub(remove.len()) + add.len()
    };
    let mut present = Ids::with_capacity_and_hasher(capacity, Default::default());
    for (i, &k) in items.iter().enumerate() {
        if let Some(n) = counts.get_mut(&k).filter(|n| **n > 0) {
            *n -= 1;
        } else {
            kept.push(i);
            if !add.is_empty() {
                present.insert(k);
            }
        }
    }
    if add.is_empty() {
        return kept;
    }
    let mut rows = Vec::with_capacity(kept.len() + add.len());
    let mut seed = kept.into_iter();
    for (j, &k) in add.iter().enumerate() {
        if !present.insert(k) {
            continue;
        }
        let end = positions.get(j).copied().unwrap_or(usize::MAX);
        rows.extend(seed.by_ref().take(end.saturating_sub(rows.len())));
        rows.push(items.len() + j);
    }
    rows.extend(seed);
    rows
}

/// Reapply or undo the recorded membership changes without replacing the
/// list itself. For scripting hooks preserve the original call order.
#[pyfunction(signature=(items,added,removed,undo,selection=None))]
pub(crate) fn revise_import<'py>(
    py: Python<'py>,
    items: &Bound<'py, PyAny>,
    added: Vec<Bound<'py, PyAny>>,
    removed: Vec<(usize, Bound<'py, PyAny>)>,
    undo: bool,
    selection: Option<&Bound<'py, PyAny>>,
) -> PyResult<()> {
    let (positions, gone): (Vec<_>, Vec<_>) = removed.into_iter().unzip();
    let (drop, put) = if undo { (added, gone) } else { (gone, added) };
    let slots = if undo { &positions[..] } else { &[] };
    if slots.windows(2).any(|w| w[0] >= w[1]) {
        return Err(pyo3::exceptions::PyValueError::new_err(
            "expected increasing import positions",
        ));
    }
    // A custom selection's discard callback can observe intermediate states.
    let ordinary = selection.is_none_or(|s| s.cast_exact::<pyo3::types::PySet>().is_ok());
    if let Some(current) = items.cast_exact::<PyList>().ok().filter(|_| ordinary) {
        let refs = current
            .iter()
            .chain(drop.iter().cloned())
            .chain(put.iter().cloned());
        if let Some(keys) = identities(refs, py)? {
            let (original, rest) = keys.split_at(current.len());
            let (discard, new) = rest.split_at(drop.len());
            let rows = revision(original, discard, new, slots);
            let out = PyList::empty(py);
            for i in rows {
                if i < original.len() {
                    out.append(current.get_item(i)?)?;
                } else {
                    out.append(&put[i - original.len()])?;
                }
            }
            current.set_slice(0, original.len(), &out)?;
            if let Some(selected) = selection {
                if !selected.is_empty()? && !drop.is_empty() {
                    selected.call_method1("difference_update", (drop,))?;
                }
            }
            return Ok(());
        }
    }
    for x in drop {
        if items.contains(&x)? {
            items.call_method1("remove", (&x,))?;
        }
        if let Some(selected) = selection {
            selected.call_method1("discard", (x,))?;
        }
    }
    for (i, x) in put.into_iter().enumerate() {
        if !items.contains(&x)? {
            if undo {
                items.call_method1("insert", (slots[i].min(items.len()?), x))?;
            } else {
                items.call_method1("append", (x,))?;
            }
        }
    }
    Ok(())
}

#[test]
fn repeated_drop_and_restore() {
    assert_eq!(
        revision(
            &[4, 7, 4, 8, 9],
            &[4, 4, 4, 77],
            &[7, 4, 4, 6],
            &[0, 1, 2, 3]
        ),
        vec![1, 6, 3, 8, 4]
    );
    assert_eq!(
        revision(&[1, 2, 3], &[2, 2], &[2, 8], &[0, usize::MAX]),
        vec![3, 0, 2, 4]
    );
    assert_eq!(revision(&[1, 2, 1], &[1], &[2, 1, 3], &[]), vec![1, 2, 5]);
}

/// A compound delete must leave each child command with the index at the
/// instant that child ran. Keep a queue of occurrences per object. A Fenwick
/// tree counts earlier removals to the left of each original occurrence.
fn removal_order(owner: &[u64], targets: &[u64]) -> Vec<usize> {
    if targets.len() > owner.len() {
        return Vec::new();
    }
    let mut head = std::collections::HashMap::<u64, usize, IdentityHash>::with_capacity_and_hasher(
        owner.len(),
        Default::default(),
    );
    let mut next = vec![None; owner.len()];
    for (i, &key) in owner.iter().enumerate().rev() {
        next[i] = head.insert(key, i);
    }
    let mut dropped = vec![0usize; owner.len() + 1];
    let mut order = Vec::with_capacity(targets.len());
    for key in targets {
        let Some(i) = head.remove(key) else {
            return Vec::new();
        };
        if let Some(j) = next[i] {
            head.insert(*key, j);
        }
        let mut k = i;
        let mut row = i;
        while k > 0 {
            row -= dropped[k];
            k &= k - 1;
        }
        order.push(row);
        k = i + 1;
        while k < dropped.len() {
            dropped[k] += 1;
            k += 1usize << k.trailing_zeros();
        }
    }
    order
}

/// Empty means at least one group needs the ordinary owner lookup (e.g.
/// nested inside another assembly) or a script overrides equality.
#[pyfunction]
pub(crate) fn removal_slots<'py>(
    owner: &Bound<'py, PyList>,
    targets: &Bound<'py, PyList>,
) -> PyResult<Vec<usize>> {
    let Some(tokens) = identities(owner.iter().chain(targets.iter()), owner.py())? else {
        return Ok(Vec::new());
    };
    let (before, keys) = tokens.split_at(owner.len());
    Ok(removal_order(before, keys))
}

#[test]
fn delete_indices_include_all_earlier_removals() {
    assert_eq!(removal_order(&[5, 7, 5, 8], &[5, 5, 8]), vec![0, 1, 1]);
    assert_eq!(
        removal_order(&[0, 2, 4, 6], &[4, 6, 0, 2]),
        vec![2, 2, 0, 0]
    );
    assert!(removal_order(&[2, 3], &[2, 2]).is_empty());
}

/// Resolve the links between named folders as a batch. Missing or
/// rejected parent rows are represented by -1, including on output.
#[pyfunction]
pub(crate) fn folder_links(mut links: Vec<i64>) -> Vec<i64> {
    // An incomplete chain is fine. A cycle anywhere above a folder
    // invalidates its direct parent too, not only the links in the cycle.
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        New,
        Active,
        Clear,
        Cyclic,
    }
    let n = links.len();
    let mut state = vec![State::New; n];
    let mut path = Vec::new();
    for start in 0..n {
        if state[start] != State::New {
            continue;
        }
        let mut at = start;
        let status = loop {
            match state[at] {
                State::New => {
                    path.push(at);
                    state[at] = State::Active;
                    if let Some(i) = usize::try_from(links[at]).ok().filter(|&i| i < n) {
                        at = i;
                    } else {
                        links[at] = -1;
                        break State::Clear;
                    }
                }
                State::Clear => break State::Clear,
                State::Active | State::Cyclic => break State::Cyclic,
            }
        };
        for index in path.drain(..) {
            state[index] = status;
            if status == State::Cyclic {
                links[index] = -1;
            }
        }
    }
    links
}

#[test]
fn cycles_invalidate_incoming_paths_but_missing_ancestors_do_not() {
    assert_eq!(folder_links(vec![4, 0, 1, 0, 5, 4]), vec![-1; 6]);
    assert_eq!(
        folder_links(vec![1, 2, 8, 1, -3, 4]),
        vec![1, 2, -1, 1, -1, 4]
    );
    assert_eq!(folder_links(vec![2, 2, 2, -1]), vec![-1; 4]);
    let path: Vec<_> = (1..=100_000).chain([-1]).collect();
    assert_eq!(folder_links(path.clone()), path);
}
