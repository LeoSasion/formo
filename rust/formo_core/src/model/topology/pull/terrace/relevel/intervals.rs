// SPDX-License-Identifier: GPL-3.0-or-later
//! Compensate every wall sharing a vertical interval, including walls
//! belonging only to stationary sectors of the junction.
use super::*;
use crate::model::topology::edit::split_edge_row;

pub(super) struct Path {
    pub tip: usize,
    ids: Vec<usize>,
}
impl Path {
    pub fn inside(&self, base: usize, top: usize) -> Result<&[usize]> {
        let at = |v| self.ids.iter().position(|&p| p == v).ok_or_else(lost);
        self.ids.get(at(base)? + 1..at(top)?).ok_or_else(lost)
    }
}

#[derive(Default)]
pub(super) struct Intervals {
    // Old station and the two neighbors a stationary wall must traverse.
    bypass: HashMap<usize, Option<[usize; 2]>>,
    insert: HashMap<[usize; 2], usize>,
    pub retired: Vec<usize>,
}

impl Rows<'_> {
    /// A cap that crosses a stationary height collapses only its first
    /// intervening interval. Extend the opposite interval to that stop.
    fn pass(&mut self, old: usize, stop: usize, other: Option<usize>) -> Result<()> {
        let edge = self.edge([old, stop])?;
        if self
            .attrs
            .edges
            .binary_search_by_key(&edge, |r| r.edge)
            .is_ok()
        {
            return conflict();
        }
        self.remove_edges.push(edge);
        if let Some(end) = other {
            let index = self.edge([old, end])?;
            for v in &mut self.mesh.edges[index] {
                if *v == old {
                    *v = stop;
                }
            }
        }
        Ok(())
    }

    pub(super) fn relocate(
        &mut self,
        intervals: &mut Intervals,
        column: &Column,
        foot: usize,
        old: usize,
        current: f64,
        point: [f64; 3],
    ) -> Result<Path> {
        if column.foot.is_some_and(|f| f != foot) {
            return Err(lost());
        }
        let fixed = &column.stations;
        let start = fixed.partition_point(|s| s.0 < current);
        let dest = fixed.partition_point(|s| s.2 == Height::Above);
        let shared = fixed.iter().any(|s| s.1 == old);
        let flush = fixed
            .get(dest)
            .filter(|s| s.2 == Height::Flush)
            .map(|s| s.1);
        if fixed[dest + usize::from(flush.is_some())..]
            .iter()
            .any(|s| s.2 != Height::Below)
        {
            return Err(lost());
        }
        let mut ids = Vec::with_capacity(fixed.len() + 2);
        ids.push(foot);
        ids.extend(fixed.iter().map(|s| s.1));
        let crosses = !shared && (start != dest || flush.is_some());
        if crosses {
            let lo = ids[start];
            let hi = ids.get(start + 1).copied();
            let (first, other) = if dest >= start {
                (hi.ok_or_else(lost)?, Some(lo))
            } else {
                (lo, hi)
            };
            self.pass(old, first, other)?;
            intervals.bypass.insert(old, hi.map(|v| pair([lo, v])));
        }
        let tip = if let Some(v) = flush {
            if self.mesh.points[v] != point {
                return Err(lost());
            }
            if !shared {
                intervals.retired.push(old);
            }
            v
        } else {
            // A common station stays with the stationary caps. Otherwise
            // the same original point continues past as many stops as needed.
            let tip = if shared {
                let v = self.mesh.points.len();
                self.mesh.points.push(point);
                v
            } else {
                self.mesh.points[old] = point;
                old
            };
            if let Some(&upper) = ids.get(dest + 1).filter(|_| shared || crosses) {
                let endpoints = pair([ids[dest], upper]);
                let edge = self.edge(endpoints)?;
                self.splits
                    .push(split_edge_row(self.mesh, edge, tip, self.attrs));
                intervals.insert.insert(endpoints, tip);
            }
            ids.insert(dest + 1, tip);
            tip
        };
        Ok(Path { tip, ids })
    }
}

impl Intervals {
    pub(super) fn stitch(&self, ring: &mut Vec<usize>) -> Result<()> {
        if !self.bypass.is_empty() && ring.iter().any(|p| self.bypass.contains_key(p)) {
            let n = ring.len();
            for (j, p) in ring.iter().enumerate() {
                if let Some(adjacent) = self.bypass.get(p) {
                    if *adjacent != Some(pair([ring[(j + n - 1) % n], ring[(j + 1) % n]])) {
                        return Err(lost());
                    }
                }
            }
            ring.retain(|p| !self.bypass.contains_key(p));
        }
        if !self.insert.is_empty() {
            for i in (0..ring.len()).rev() {
                let edge = pair([ring[i], ring[(i + 1) % ring.len()]]);
                if let Some(&v) = self.insert.get(&edge) {
                    ring.insert(i + 1, v);
                }
            }
        }
        Ok(())
    }
}
