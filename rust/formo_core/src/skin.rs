// SPDX-License-Identifier: GPL-3.0-or-later
//! The inspector groups faces by original vertex identity. A repeated
//! face is reported but does not turn an ordinary boundary into a wall.
use std::collections::HashMap;

pub(crate) mod incidence;
pub(crate) mod volume;

// Least cyclic rotation. After k equal corners, a losing start and the
// next k offsets all lose to the corresponding offsets of the other
// candidate. This also handles repeated vertices in legacy walks in O(n).
fn start(ring: &[usize]) -> usize {
    let n = ring.len();
    let (mut i, mut j, mut same) = (0, 1, 0);
    while i < n && j < n && same < n {
        let a = ring[(i + same) % n];
        let b = ring[(j + same) % n];
        if a == b {
            same += 1;
            continue;
        }
        if a > b {
            i += same + 1;
        } else {
            j += same + 1;
        }
        if i == j {
            j += 1;
        }
        same = 0;
    }
    i.min(j)
}

// Compare walks in both directions. Keep every corner and every step,
// including repeated vertices. Neither coordinates nor winding identify
// the face. Only the key is rotated, never the mesh or its corner data.
fn boundary(ring: &[usize]) -> Vec<usize> {
    let mut key: Vec<_> = ring.iter().rev().copied().collect();
    let reverse = start(&key);
    key.rotate_left(reverse);
    let forward = start(ring);
    if ring[forward..]
        .iter()
        .chain(&ring[..forward])
        .cmp(key.iter())
        .is_lt()
    {
        key.copy_from_slice(ring);
        key.rotate_left(forward);
    }
    key
}

/// Each later copy names its first occurrence. Ring order among holes is
/// immaterial, but losing a hole, even a repeated one, changes the boundary.
pub(crate) fn originals(faces: &[Vec<Vec<usize>>]) -> impl Iterator<Item = Option<usize>> + '_ {
    let mut seen = HashMap::with_capacity(faces.len());
    faces.iter().enumerate().map(move |(i, rings)| {
        let outer = rings.first().map_or_else(Vec::new, |r| boundary(r));
        let mut holes: Vec<_> = rings.iter().skip(1).map(|r| boundary(r)).collect();
        holes.sort_unstable();
        let first = *seen.entry((outer, holes)).or_insert(i);
        (i != first).then_some(first)
    })
}

pub(crate) struct Interior {
    first: Vec<bool>,
    counts: Vec<usize>,
    uses: Vec<(usize, usize)>,
}

impl Interior {
    /// Input faces exclude marked partitions. Outer and hole rings have
    /// different roles, even when the same vertices occur in both.
    pub(crate) fn new(faces: &[Vec<Vec<usize>>]) -> Self {
        let first = originals(faces).map(|source| source.is_none()).collect();
        Self {
            first,
            counts: Vec::new(),
            uses: Vec::new(),
        }
    }

    /// Feed the same edge ordinals used for the all-face incidence tests.
    pub(crate) fn visit(&mut self, face: usize, edge: usize) {
        if self.first[face] {
            if edge >= self.counts.len() {
                self.counts.resize(edge + 1, 0);
            }
            self.counts[edge] += 1;
            self.uses.push((face, edge));
        }
    }

    /// Each list stays in input face order. The original inspector places
    /// all copies before walls, including a wall that itself has a copy.
    pub(crate) fn finish(self) -> (Vec<usize>, Vec<usize>) {
        let mut walls = self.first;
        let copies = walls
            .iter()
            .enumerate()
            .filter_map(|(i, &first)| (!first).then_some(i))
            .collect();
        for (face, edge) in self.uses {
            if self.counts[edge] <= 2 {
                walls[face] = false;
            }
        }
        let walls = walls
            .into_iter()
            .enumerate()
            .filter_map(|(i, wall)| wall.then_some(i))
            .collect();
        (copies, walls)
    }
}

/// The Python host can supply loose face sets without an indexed edge
/// table. Intern only the boundary steps it actually supplied.
#[cfg(feature = "python")]
pub(crate) fn from_loops(faces: &[Vec<Vec<usize>>]) -> Vec<usize> {
    let mut edges = std::collections::HashMap::new();
    let mut scan = Interior::new(faces);
    for (index, face) in faces.iter().enumerate() {
        for ring in face {
            for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                let next = edges.len();
                let edge = *edges.entry([a.min(b), a.max(b)]).or_insert(next);
                scan.visit(index, edge);
            }
        }
    }
    let (mut copies, walls) = scan.finish();
    copies.extend(walls);
    copies
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyclic_keys_match_all_starts_and_directions_of_short_walks() {
        assert!(boundary(&[]).is_empty());
        for n in 1..=8 {
            for mut code in 0..3usize.pow(n) {
                let ring: Vec<usize> = (0..n)
                    .map(|_| {
                        let next = code % 3;
                        code /= 3;
                        next
                    })
                    .collect();
                let mut expected = ring.clone();
                for mut trial in [ring.clone(), ring.iter().rev().copied().collect()] {
                    for _ in 0..n {
                        trial.rotate_left(1);
                        expected = expected.min(trial.clone());
                    }
                }
                assert_eq!(boundary(&ring), expected, "{ring:?}");
            }
        }
        let mut large = vec![7; 64_000];
        large[17] = 1;
        large[32_023] = 2;
        let key = boundary(&large);
        large.rotate_left(37_005);
        large.reverse();
        assert_eq!(boundary(&large), key);
    }

    #[test]
    fn concave_walks_and_holes_keep_their_connectivity() {
        let outside = vec![8, 9, 10, 11];
        let a = vec![0, 1, 2, 3, 4];
        let b = vec![0, 1, 2, 4, 3];
        let reversed = vec![1, 0, 4, 3, 2];
        let rows = [
            vec![a.clone()],
            vec![b.clone()],
            vec![reversed.clone()],
            vec![outside.clone(), a.clone()],
            vec![outside.clone(), b],
            vec![outside.clone(), reversed.clone()],
            vec![outside.clone(), a.clone(), reversed],
            vec![a, outside],
        ];
        assert_eq!(
            originals(&rows).collect::<Vec<_>>(),
            [None, None, Some(0), None, None, Some(3), None, None]
        );
    }
}
