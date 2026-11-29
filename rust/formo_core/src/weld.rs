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

type Cell = (i64, i64, i64);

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

fn cell_block((x, y, z): Cell) -> (Cell, u8) {
    let slot = (x & 1) | ((y & 1) << 1) | ((z & 1) << 2);
    ((x >> 1, y >> 1, z >> 1), 1 << slot)
}

/// A 3×3×3 neighbourhood intersects at most eight 2×2×2 blocks. Each
/// block's occupied-cell mask makes the lookup exact, including across zero.
fn candidates(cells: &[Cell]) -> Vec<bool> {
    let mut blocks: CellMap<u8> = CellMap::with_capacity_and_hasher(cells.len(), Default::default());
    for &cell in cells {
        let (block, bit) = cell_block(cell);
        *blocks.entry(block).or_default() |= bit;
    }
    let adjacent = |axis: i64, lower: u8, upper: u8| {
        if axis & 1 == 0 {
            (axis.wrapping_sub(1) >> 1, upper)
        } else {
            (axis.wrapping_add(1) >> 1, lower)
        }
    };
    cells.iter().map(|&cell| {
        let (block, bit) = cell_block(cell);
        if blocks[&block] & !bit != 0 {
            return true;
        }
        let xs = [(block.0, 0xff), adjacent(cell.0, 0x55, 0xaa)];
        let ys = [(block.1, 0xff), adjacent(cell.1, 0x33, 0xcc)];
        let zs = [(block.2, 0xff), adjacent(cell.2, 0x0f, 0xf0)];
        (1..8).any(|axes| {
            let (x, mx) = xs[axes & 1];
            let (y, my) = ys[(axes >> 1) & 1];
            let (z, mz) = zs[axes >> 2];
            blocks.get(&(x, y, z)).is_some_and(|&mask| mask & mx & my & mz != 0)
        })
    }).collect()
}

/// ``(vertex positions as float32, point → vertex, the point each vertex
/// was made at)``, vertices in the order bulk_weld's vertex list holds
/// them.
pub fn weld(pos: &[[f32; 3]], scale: f64, tol2: f64) -> (Vec<[f32; 3]>, Vec<i64>, Vec<i64>) {
    let n = pos.len();
    let mut cell_of: Vec<Cell> = Vec::with_capacity(n);
    let mut index: CellMap<usize> = CellMap::with_capacity_and_hasher(n, Default::default());
    let mut cells: Vec<Cell> = Vec::new();
    let mut first: Vec<usize> = Vec::new();
    let mut point_cell: Vec<usize> = Vec::with_capacity(n);
    for (i, p) in pos.iter().enumerate() {
        let c = (
            (p[0] as f64 * scale).round_ties_even() as i64,
            (p[1] as f64 * scale).round_ties_even() as i64,
            (p[2] as f64 * scale).round_ties_even() as i64,
        );
        cell_of.push(c);
        let k = *index.entry(c).or_insert_with(|| {
            cells.push(c);
            first.push(i);
            cells.len() - 1
        });
        point_cell.push(k);
    }
    let nu = cells.len();
    drop(index);
    let candidate = candidates(&cells);
    // Lone cells first, in creation order: one vertex each.
    let mut vpos: Vec<[f32; 3]> = Vec::new();
    let mut origin: Vec<i64> = Vec::new();
    let mut cell_vid = vec![-1i64; nu];
    for u in 0..nu {
        if !candidate[u] {
            cell_vid[u] = vpos.len() as i64;
            vpos.push(pos[first[u]]);
            origin.push(first[u] as i64);
        }
    }
    let mut ids = vec![0i64; n];
    for i in 0..n {
        let u = point_cell[i];
        if !candidate[u] {
            ids[i] = cell_vid[u];
        }
    }
    // Candidate points, replayed in input order. A lone cell cannot be
    // reached by any of these neighbour probes.
    let mut registry: CellMap<usize> = CellMap::default();
    for i in 0..n {
        let u = point_cell[i];
        if !candidate[u] {
            continue;
        }
        let k = cell_of[i];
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
                            if let Some(&nb) = registry.get(&(k.0 + dx, k.1 + dy, k.2 + dz)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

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
