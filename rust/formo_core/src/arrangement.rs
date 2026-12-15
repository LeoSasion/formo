// SPDX-License-Identifier: GPL-3.0-or-later
//! Segment splitting and graph assembly for the planar arrangement.

use std::collections::{HashMap, HashSet};

use pyo3::exceptions::{PyOverflowError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyFloat, PyInt, PyList, PySet, PyTuple};

type Point = (f64, f64);
type Piece = (Point, Point);
type Split = (f64, Point);
type GraphRow = (Point, Point, Vec<usize>);
const PARALLEL_EPS: f64 = 1e-9;

struct Segment {
    a: Point,
    b: Point,
    dx: f64,
    dy: f64,
    length2: f64,
}

impl Segment {
    fn new((a, b): Piece) -> Self {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        Self { a, b, dx, dy, length2: dx * dx + dy * dy }
    }

    fn at(&self, t: f64) -> Point {
        (self.a.0 + t * self.dx, self.a.1 + t * self.dy)
    }

    fn parameter(&self, point: Point, distance2: f64, eps: f64) -> Option<f64> {
        if self.length2 < 1e-12 {
            return None;
        }
        let t = ((point.0 - self.a.0) * self.dx
            + (point.1 - self.a.1) * self.dy) / self.length2;
        let (px, py) = self.at(t);
        let x = point.0 - px;
        let y = point.1 - py;
        if x * x + y * y > distance2 || t < -eps || t > 1.0 + eps {
            return None;
        }
        Some(0.0_f64.max(t).min(1.0))
    }

    fn append_splits(&self, other: &Self, distance2: f64, eps: f64, out: &mut Vec<Split>) {
        let cross = self.dx * other.dy - self.dy * other.dx;
        let x = other.a.0 - self.a.0;
        let y = other.a.1 - self.a.1;
        let offset_cross = x * self.dy - y * self.dx;
        if cross.abs() > PARALLEL_EPS {
            let t = (x * other.dy - y * other.dx) / cross;
            let u = offset_cross / cross;
            let range = -eps..=1.0 + eps;
            if range.contains(&t) && range.contains(&u) {
                let point = self.at(t);
                if let Some(key) = self.parameter(point, distance2, eps) {
                    out.push((key, point));
                }
            }
        } else if offset_cross.abs() < PARALLEL_EPS {
            for point in [other.a, other.b] {
                if let Some(key) = self.parameter(point, distance2, eps) {
                    out.push((key, point));
                }
            }
            for point in [self.a, self.b] {
                if other.parameter(point, distance2, eps).is_some() {
                    if let Some(key) = self.parameter(point, distance2, eps) {
                        out.push((key, point));
                    }
                }
            }
        }
    }
}

fn box_neighbours(segments: &[Segment], on_seg: f64, eps: f64) -> Vec<Vec<usize>> {
    let mut longest = 0.0_f64;
    let boxes: Vec<_> = segments.iter().map(|s| {
        let x0 = s.a.0.min(s.b.0);
        let x1 = s.a.0.max(s.b.0);
        let y0 = s.a.1.min(s.b.1);
        let y1 = s.a.1.max(s.b.1);
        longest = longest.max(x1 - x0).max(y1 - y0);
        (x0, x1, y0, y1)
    }).collect();
    // Pad both boxes to keep all tolerant crossings, including near endpoints.
    let reach = 4.0 * (on_seg + 2.0 * eps * longest) + PARALLEL_EPS;
    let mut order: Vec<_> = (0..segments.len()).collect();
    order.sort_by(|&i, &j| boxes[i].0.partial_cmp(&boxes[j].0).unwrap());
    let mut near = vec![Vec::new(); segments.len()];
    for (pos, &i) in order.iter().enumerate() {
        let (_, x1, y0, y1) = boxes[i];
        for &j in &order[pos + 1..] {
            let (bx0, _, by0, by1) = boxes[j];
            if bx0 > x1 + reach {
                break;
            }
            if by0 <= y1 + reach && y0 <= by1 + reach {
                near[i].push(j);
                near[j].push(i);
            }
        }
    }
    // Stable split sorting keeps the first coordinates in each welded cell.
    for row in &mut near {
        row.sort_unstable();
    }
    near
}

#[pyfunction]
pub(crate) fn arrangement_graph_rows(
    py: Python<'_>, segments: Vec<Piece>, grid: f64, on_seg: f64, eps: f64,
) -> PyResult<Vec<GraphRow>> {
    for (a, b) in &segments {
        for value in [a.0, a.1, b.0, b.1] {
            if value.is_nan() {
                return Err(PyValueError::new_err("cannot convert float NaN to integer"));
            }
            if value.is_infinite() {
                return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
            }
        }
    }
    py.detach(|| {
        let segments: Vec<_> = segments.into_iter().map(Segment::new).collect();
        let near = box_neighbours(&segments, on_seg, eps);
        let distance2 = on_seg * on_seg;
        let mut vertices = HashMap::with_capacity(segments.len());
        let mut edges = HashSet::with_capacity(segments.len());
        let mut rows: Vec<GraphRow> = Vec::with_capacity(segments.len());
        for (s, neighbours) in segments.iter().zip(near) {
            let mut splits = vec![
                (s.parameter(s.a, distance2, eps).unwrap_or(0.0), s.a),
                (s.parameter(s.b, distance2, eps).unwrap_or(0.0), s.b),
            ];
            for j in neighbours {
                s.append_splits(&segments[j], distance2, eps, &mut splits);
            }
            splits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            // Repeated hits at one endpoint weld to the same vertex.
            splits.dedup_by(|a, b| a.1 == b.1);
            let mut previous: Option<usize> = None;
            for (_, point) in splits {
                // Rounded floats represent every integer key that the float
                // division can produce, including keys beyond i64.
                let rounded = ((point.0 / grid).round_ties_even() + 0.0,
                               (point.1 / grid).round_ties_even() + 0.0);
                if !rounded.0.is_finite() || !rounded.1.is_finite() {
                    return Err(PyOverflowError::new_err("cannot convert float infinity to integer"));
                }
                let index = *vertices.entry((rounded.0.to_bits(), rounded.1.to_bits()))
                    .or_insert_with(|| {
                        let index = rows.len();
                        rows.push((rounded, point, Vec::new()));
                        index
                    });
                if let Some(from) = previous {
                    if from != index && edges.insert((from.min(index), from.max(index))) {
                        rows[from].2.push(index);
                        rows[index].2.push(from);
                    }
                }
                previous = Some(index);
            }
        }
        Ok(rows)
    })
}

// Each row contains (destination, angle) in the original seed order.
// Use flat edge slots so that finding the next clockwise half-edge is
// constant time even at a junction of many rays.
type Fan = Vec<(usize, f64)>;

fn walk(rows: &[Fan]) -> Result<Vec<Vec<usize>>, &'static str> {
    let size = rows.iter().map(Vec::len).sum();
    let mut starts = Vec::with_capacity(rows.len() + 1);
    let mut ends = Vec::with_capacity(size);
    let mut reverse = vec![usize::MAX; size];
    let mut unmatched = HashMap::with_capacity(size / 2);
    for (u, row) in rows.iter().enumerate() {
        starts.push(ends.len());
        for &(v, angle) in row {
            if u == v || v >= rows.len() || !angle.is_finite() {
                return Err("Invalid graph");
            }
            let at = ends.len();
            if let Some(other) = unmatched.remove(&(v, u)) {
                reverse[at] = other;
                reverse[other] = at;
            } else if unmatched.insert((u, v), at).is_some() {
                return Err("Invalid graph");
            }
            ends.push(v);
        }
    }
    if !unmatched.is_empty() {
        return Err("Invalid graph");
    }
    drop(unmatched);
    starts.push(size);
    // Removing a leaf changes just one surviving degree. Do not rescan
    // unrelated rings once per segment of a long spur.
    let mut degree: Vec<_> = rows.iter().map(Vec::len).collect();
    let mut leaves: Vec<_> = (0..rows.len()).filter(|&i| degree[i] == 1).collect();
    while let Some(u) = leaves.pop() {
        if degree[u] == 0 {
            continue;
        }
        degree[u] = 0;
        for &(v, _) in &rows[u] {
            if degree[v] > 0 {
                degree[v] -= 1;
                if degree[v] == 1 {
                    leaves.push(v);
                }
            }
        }
    }
    let mut next = vec![usize::MAX; size];
    let mut fan = Vec::new();
    for (u, row) in rows.iter().enumerate() {
        if degree[u] < 2 {
            continue;
        }
        fan.clear();
        fan.extend((0..row.len()).filter(|&j| degree[row[j].0] > 0));
        if fan.len() > 2 {
            fan.sort_by(|&i, &j| {
                row[i]
                    .1
                    .partial_cmp(&row[j].1)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let base = starts[u];
        if let Some(&last) = fan.last() {
            let mut prior = last;
            for &j in &fan {
                next[reverse[base + j]] = base + prior;
                prior = j;
            }
        }
    }
    let mut loops = Vec::new();
    for seed in 0..size {
        if next[seed] == usize::MAX {
            continue;
        }
        let mut cycle = Vec::new();
        let mut e = seed;
        while next[e] != usize::MAX {
            cycle.push(ends[reverse[e]]);
            e = std::mem::replace(&mut next[e], usize::MAX);
            if cycle.len() > 100_000 {
                break;
            }
        }
        if cycle.len() >= 3 {
            loops.push(cycle);
        }
    }
    Ok(loops)
}

#[pyfunction]
pub(crate) fn arrangement_cycles(py: Python<'_>, rows: Vec<Fan>) -> PyResult<Vec<Vec<usize>>> {
    py.detach(|| walk(&rows)).map_err(PyValueError::new_err)
}

// The integer tuple, including its Python hash, decides set iteration order.
// A rounded coordinate need not fit in i64 on a large imported drawing.
fn weld_tuple(py: Python<'_>, (x, y): Point) -> PyResult<Bound<'_, PyTuple>> {
    const LIMIT: f64 = 9223372036854775808.0;
    if x.abs() < LIMIT && y.abs() < LIMIT {
        (x as i64, y as i64).into_pyobject(py)
    } else {
        let integer = py.get_type::<PyInt>();
        (integer.call1((x,))?, integer.call1((y,))?).into_pyobject(py)
    }
}

type Trace<'py> = (Bound<'py, PyList>, Vec<Bound<'py, PyTuple>>, Vec<Vec<usize>>);

/// Connect the native split graph to the cycle walk without exporting its
/// integer adjacency lists or re-importing the same indices with angles.
/// The returned edges refer to the same coordinate tuples as the point table.
#[pyfunction]
pub(crate) fn arrangement_trace<'py>(
    py: Python<'py>, segments: Vec<Piece>, grid: f64, on_seg: f64, eps: f64,
    with_edges: bool, trig: &Bound<'py, PyAny>,
) -> PyResult<Trace<'py>> {
    let graph = arrangement_graph_rows(py, segments, grid, on_seg, eps)?;
    let mut keys = Vec::with_capacity(graph.len());
    let mut points = Vec::with_capacity(graph.len());
    let mut ids = HashMap::with_capacity(graph.len());
    for &(key, xy, _) in &graph {
        let pair = weld_tuple(py, key)?;
        // Keys remain alive and unique for the whole walk over both sets.
        ids.insert(pair.as_ptr(), keys.len());
        keys.push(pair);
        points.push(xy.into_pyobject(py)?);
    }
    let index = |k: &Bound<'py, PyAny>| {
        ids.get(&k.as_ptr()).copied().ok_or_else(|| PyValueError::new_err("Invalid vertex key"))
    };
    let edges = PyList::empty(py);
    let mut rows = Vec::with_capacity(graph.len());
    let mut deferred = Vec::new();
    let set = py.get_type::<PySet>();
    for (i, &(_, (x, y), ref neighbours)) in graph.iter().enumerate() {
        let original = PySet::empty(py)?;
        for &j in neighbours {
            original.add(&keys[j])?;
        }
        // A rebuild also needs the dangling edges, before leaf removal.
        if with_edges {
            for k in original.iter() {
                let j = index(&k)?;
                if i < j {
                    edges.append((&points[i], &points[j]))?;
                }
            }
        }
        // A copy can iterate differently. Its order decides both cycle seeds
        // and ties between equal atan2 values, even at a two-edge corner.
        let copied = set.call1((&original,))?.cast_into::<PySet>()?;
        let mut fan = Vec::with_capacity(neighbours.len());
        for k in copied.iter() {
            let j = index(&k)?;
            let angle = if neighbours.len() > 2 {
                let (a, b) = graph[j].1;
                let value = trig.call_method1(pyo3::intern!(py, "atan2"), (b - y, a - x))?;
                if let Ok(number) = value.cast_exact::<PyFloat>() {
                    number.value()
                } else {
                    // A host hook can return an object with __float__. The
                    // old rows were converted only after all angle calls.
                    deferred.push((i, fan.len(), value));
                    0.
                }
            } else {
                0.
            };
            fan.push((j, angle));
        }
        rows.push(fan);
    }
    for (i, j, value) in &deferred {
        rows[*i][*j].1 = value.extract()?;
    }
    drop(keys);
    drop(ids);
    drop(graph);
    let loops = py.detach(|| walk(&rows)).map_err(PyValueError::new_err)?;
    Ok((edges, points, loops))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spur_and_two_ordered_cycles() {
        let rows = vec![
            vec![(1, 0.), (2, -0.), (3, 1.)],
            vec![(0, 0.), (2, 0.)],
            vec![(1, 0.), (0, 0.)],
            vec![(0, 0.)],
        ];
        assert_eq!(walk(&rows), Ok(vec![vec![0, 1, 2], vec![0, 2, 1]]));
        assert!(walk(&[vec![(1, 0.)], vec![]]).is_err());
        assert!(walk(&[vec![(0, 0.)]]).is_err());
        assert!(walk(&[vec![(1, 0.), (1, 0.)], vec![(0, 0.)]]).is_err());
        assert!(walk(&[vec![(1, f64::NAN)], vec![(0, 0.)]]).is_err());
    }
    #[test]
    fn long_walk_stops_after_the_extra_step() {
        let n = 100_004;
        let rows: Vec<_> = (0..n)
            .map(|i| vec![((i + 1) % n, 0.), ((i + n - 1) % n, 1.)])
            .collect();
        let result = walk(&rows).unwrap();
        assert_eq!(result[0].len(), 100_001);
        assert_eq!(result[1].len(), 100_001);
        // In reverse order each leftover seed reaches the visited path
        // in one step. The legacy three-vertex minimum drops those walks.
        assert_eq!(result.len(), 3);
        assert_eq!(result[2], (100_001..n).collect::<Vec<_>>());
        assert_eq!(result[1][1], n - 1);
    }
}
