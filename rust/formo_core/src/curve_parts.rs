// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered connected runs for the edges of one curve.
use pyo3::{exceptions::PyValueError, prelude::*};
use std::collections::HashMap;
#[derive(Default)]
struct Incident {
    degree: usize,
    first: usize,
    second: usize,
}
impl Incident {
    fn add(&mut self, i: usize) {
        match self.degree {
            0 => self.first = i,
            1 => self.second = i,
            _ => {}
        }
        self.degree += 1;
    }
}

// A seed touching a break is walked before any complete loops. Only
// two-edge junctions have a continuation; in that case the next edge
// is unique even if the original set used a different iteration order.
fn partition(rows: &[[i64; 3]], breaks: &[i64]) -> Result<Vec<i64>, &'static str> {
    let mut first = HashMap::with_capacity(rows.len());
    let mut around: HashMap<i64, Incident> = HashMap::with_capacity(rows.len());
    for (i, &[e, a, b]) in rows.iter().enumerate() {
        let j = *first.entry(e).or_insert(i);
        if j != i {
            if rows[i] != rows[j] {
                return Err("inconsistent edge identity");
            }
            continue;
        }
        around.entry(a).or_default().add(i);
        if a != b {
            around.entry(b).or_default().add(i);
        }
    }
    for v in breaks {
        if let Some(x) = around.get_mut(v) {
            x.degree = 0;
        }
    }
    let mut ranks = vec![-1; rows.len()];
    let mut rank = 0;
    for seeded in [true, false] {
        for (i, &[id, a, b]) in rows.iter().enumerate() {
            if ranks[i] >= 0 || first[&id] != i {
                continue;
            }
            let start = around[&a].degree != 2;
            let end = around[&b].degree != 2;
            if seeded && !start && !end {
                continue;
            }
            let mut v = if !start && end { b } else { a };
            let mut e = i;
            while ranks[e] < 0 {
                ranks[e] = rank;
                let [_, x, y] = rows[e];
                v = if v == x { y } else { x };
                let next = &around[&v];
                if next.degree != 2 {
                    break;
                }
                e = if next.first == e {
                    next.second
                } else {
                    next.first
                };
            }
            rank += 1;
        }
    }
    for (i, &[id, _, _]) in rows.iter().enumerate() {
        if ranks[i] < 0 {
            ranks[i] = ranks[first[&id]];
        }
    }
    Ok(ranks)
}

/// None means that every edge keeps its original curve id. IDs sent to
/// this routine are temporary identities, not user-assigned curve numbers.
#[pyfunction]
pub(crate) fn curve_partitions(
    py: Python<'_>,
    rows: Vec<i64>,
    breaks: Vec<i64>,
) -> PyResult<Option<Vec<i64>>> {
    let (triples, rest) = rows.as_chunks::<3>();
    if !rest.is_empty() {
        return Err(PyValueError::new_err("expected edge triples"));
    }
    let labels = py
        .detach(|| partition(triples, &breaks))
        .map_err(PyValueError::new_err)?;
    Ok(labels.iter().any(|i| *i != 0).then_some(labels))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn start_from_open_chains_in_input_order() {
        let ring = [[0, 1, 2], [1, 2, 3], [2, 3, 1]];
        assert_eq!(partition(&ring, &[2, 3]).unwrap(), [0, 1, 0]);
        let rows = [ring[0], ring[1], ring[2], [3, 6, 5], ring[0]];
        assert_eq!(partition(&rows, &[]).unwrap(), [1, 1, 1, 0, 1]);
        assert!(partition(&[[1, 0, 1], [1, 2, 3]], &[]).is_err());
    }
}

type Junction = [[f32; 3]; 4];

fn cuts_at([p, a, b, u]: Junction, h: crate::facegeom::Hypot) -> bool {
    use crate::facegeom::{length, V3};
    let v = |[x, y, z]: [f32; 3]| V3(x, y, z);
    let p = v(p);
    let (a, b, u) = (v(a).sub(p), v(b).sub(p), v(u).sub(p));
    let mut normal = a.cross(b, h);
    let len = length(normal, h);
    // The order of the incident pair affects this threshold at one ULP.
    if f64::from(len) <= 1e-6 * f64::from(length(a, h)) * f64::from(length(b, h)) {
        return true;
    }
    // QVector3D::normalize does not zero tiny normals, unlike normalized().
    if !((len - 1.).abs() <= 1e-5 || len.abs() <= 1e-5) {
        normal = normal.div(len)
    }
    let lu = f64::from(length(u, h));
    lu <= 1e-12 || f64::from(u.dot(normal, h)).abs() < 0.05 * lu
}

fn qt_cuts_at(qt: &Bound<'_, PyAny>, [p, a, b, u]: Junction) -> PyResult<bool> {
    let v = |[x, y, z]: [f32; 3]| qt.call1((x, y, z));
    let p = v(p)?;
    let sub = |q| v(q)?.call_method1("__sub__", (&p,));
    let len = |q: &Bound<'_, PyAny>| q.call_method0("length")?.extract::<f64>();
    let a = sub(a)?;
    let b = sub(b)?;
    let n = qt.call_method1("crossProduct", (&a, &b))?;
    if len(&n)? <= 1e-6 * len(&a)? * len(&b)? {
        return Ok(true);
    }
    n.call_method0("normalize")?;
    let u = sub(u)?;
    let lu = len(&u)?;
    Ok(lu <= 1e-12
        || qt
            .call_method1("dotProduct", (&u, &n))?
            .extract::<f64>()?
            .abs()
            < 0.05 * lu)
}

#[pyfunction(signature=(rows,hypot=None,*,qt_vector=None))]
pub(crate) fn curve_junction_cuts(
    py: Python<'_>,
    rows: Vec<f32>,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Vec<usize>> {
    let (xyz, rem) = rows.as_chunks::<3>();
    let (groups, rest) = xyz.as_chunks::<4>();
    if !rem.is_empty() || !rest.is_empty() {
        return Err(PyValueError::new_err(
            "expected four xyz sites per incident test",
        ));
    }
    if let Some(h) = hypot.map(crate::hypot_of).transpose()? {
        return Ok(py.detach(|| {
            groups
                .iter()
                .copied()
                .enumerate()
                .filter_map(|(i, row)| cuts_at(row, h).then_some(i))
                .collect()
        }));
    }
    let qt = qt_vector.ok_or_else(|| PyValueError::new_err("expected Qt vectors"))?;
    let mut cuts = Vec::new();
    for (i, &row) in groups.iter().enumerate() {
        if qt_cuts_at(qt, row)? {
            cuts.push(i);
        }
    }
    Ok(cuts)
}
