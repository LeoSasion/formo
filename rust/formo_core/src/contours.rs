// SPDX-License-Identifier: GPL-3.0-or-later
//! First-use vertex positions and simple disjoint cycles of a welded region.
//! The host supplies the seed order, including the direction of each seed.
#![forbid(unsafe_code)]

use std::collections::HashMap;

/// A run of collapsed corners must not steal the coordinate of the first
/// corner on a real edge. The last edge can introduce corner zero.
#[cfg(any(feature = "python", test))]
pub fn boundary_plan(rings: &[Vec<i64>]) -> Vec<[i64; 2]> {
    let n = rings.iter().map(Vec::len).sum();
    let mut positions = HashMap::with_capacity(n);
    let mut slots = HashMap::with_capacity(n);
    let mut uses = Vec::with_capacity(n);
    let mut base = 0;
    for ring in rings {
        for (k, &a) in ring.iter().enumerate() {
            let j = (k + 1) % ring.len();
            let b = ring[j];
            if a == b {
                continue;
            }
            let endpoints = [a.min(b), a.max(b)];
            let index = *slots.entry(endpoints).or_insert_with(|| {
                let left = *positions.entry(a).or_insert((base + k) as i64);
                let right = *positions.entry(b).or_insert((base + j) as i64);
                uses.push(([left, right], 0u8));
                uses.len() - 1
            });
            uses[index].1 += 1;
            if uses[index].1 > 2 {
                return Vec::new();
            }
        }
        base += ring.len();
    }
    uses.into_iter()
        .filter_map(|(pair, n)| (n == 1).then_some(pair))
        .collect()
}

/// Each boundary vertex has two distinct neighbours. Removing its record
/// during traversal marks both incident edges visited in that cycle.
pub fn trace_plan(edges: &[[i64; 2]]) -> Vec<Vec<i64>> {
    use std::collections::hash_map::Entry;
    let mut adjacent = HashMap::with_capacity(edges.len());
    for &[a, b] in edges {
        if a == b {
            return Vec::new();
        }
        for (src, dst) in [(a, b), (b, a)] {
            match adjacent.entry(src) {
                Entry::Vacant(v) => {
                    v.insert((dst, None));
                }
                Entry::Occupied(mut e) => {
                    let (other, second) = e.get_mut();
                    if *other == dst || second.is_some() {
                        return Vec::new();
                    }
                    *second = Some(dst);
                }
            }
        }
    }
    if adjacent.values().any(|(_, b)| b.is_none()) {
        return Vec::new();
    }
    let mut result = Vec::new();
    for &[start, mut current] in edges {
        if adjacent.remove(&start).is_none() {
            continue;
        }
        let mut prev = start;
        let mut chain = vec![start];
        while current != start {
            let Some((a, Some(b))) = adjacent.remove(&current) else {
                return Vec::new();
            };
            chain.push(current);
            let next = if a == prev { b } else { a };
            prev = current;
            current = next;
        }
        result.push(chain);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_nonzero_edge_owns_the_corner_and_order() {
        let raw = [vec![1, 1, 2, 3], vec![2, 1, 4]];
        assert_eq!(boundary_plan(&raw), [[2, 3], [3, 1], [1, 6], [6, 2]]);
        assert_eq!(
            trace_plan(&[[6, 1], [3, 1], [2, 6], [3, 2]]),
            [vec![6, 1, 3, 2]]
        );
        assert_eq!(
            boundary_plan(&[vec![], vec![1, 2, 2, 3]]),
            [[0, 1], [1, 3], [3, 0]]
        );
    }

    #[test]
    fn touching_repeated_and_open_boundaries_do_not_publish_fragments() {
        assert!(boundary_plan(&[vec![1, 2, 3], vec![2, 1, 4], vec![1, 2, 5]]).is_empty());
        assert!(trace_plan(&[[2, 3], [3, 2]]).is_empty());
        assert!(trace_plan(&[[2, 2]]).is_empty());
        assert!(trace_plan(&[[1, 3], [2, 3], [1, 2], [8, 9]]).is_empty());
        assert!(trace_plan(&[[1, 3], [2, 3], [1, 2], [1, 5], [5, 6], [6, 1]]).is_empty());
    }

    #[test]
    fn first_supplied_seed_wins_in_each_component() {
        let edges = [[8, 7], [3, 1], [3, 2], [7, 9], [8, 9], [1, 2]];
        assert_eq!(trace_plan(&edges), [vec![8, 7, 9], vec![3, 1, 2]]);
    }
}
