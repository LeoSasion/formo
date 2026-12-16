// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;

pub(crate) fn first_rows(
    ids: &[i64],
    vertex_count: Option<usize>,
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
            let rank = ranks
                .get_mut(id as usize)
                .ok_or("Invalid IGZ vertex index")?;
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
