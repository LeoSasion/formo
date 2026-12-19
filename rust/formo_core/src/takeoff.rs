// SPDX-License-Identifier: GPL-3.0-or-later
//! Entity counts and ordered paint takeoff. A shape stores vertex and edge
//! counts followed by the outer loop length of every face. Slots and areas
//! omit unpainted faces. Placements reference rows in traversal order.
#![forbid(unsafe_code)]

#[derive(Debug, Default, PartialEq)]
pub struct Totals {
    pub geometry: [i64; 4],
    pub faces: Vec<i64>,
    pub painted: Vec<f64>,
}

pub fn reduce(
    shapes: &[Vec<i64>],
    slots: &[Vec<i64>],
    areas: &[Vec<f64>],
    uses: &[i64],
) -> Option<Totals> {
    if shapes.len() != slots.len() || shapes.len() != areas.len() {
        return None;
    }
    let mut out = Totals::default();
    let mut seen = vec![None; shapes.len()];
    for &id in uses {
        let i = usize::try_from(id).ok()?;
        let cached = seen.get_mut(i)?;
        let counts = if let Some(value) = *cached {
            value
        } else {
            let [vertices, edges, loops @ ..] = shapes[i].as_slice() else {
                return None;
            };
            if shapes[i].iter().any(|&n| n < 0)
                || slots[i].len() != areas[i].len()
                || slots[i].len() > loops.len()
            {
                return None;
            }
            let triangles = loops
                .iter()
                .filter(|&&n| n >= 3)
                .try_fold(0i64, |sum, n| sum.checked_add(n - 2))?;
            let counts = [
                *vertices,
                *edges,
                i64::try_from(loops.len()).ok()?,
                triangles,
            ];
            *cached = Some(counts);
            counts
        };
        for (total, count) in out.geometry.iter_mut().zip(counts) {
            *total = total.checked_add(count)?;
        }
        // Reducing a whole prototype to an area subtotal before adding
        // it again changes low bits and occasionally formatted quantities.
        for (&slot, &area) in slots[i].iter().zip(&areas[i]) {
            let index = usize::try_from(slot).ok()?;
            if index == out.faces.len() {
                out.faces.push(0);
                out.painted.push(0.);
            }
            *out.faces.get_mut(index)? += 1;
            out.painted[index] += area;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_takeoff_keeps_small_terms_and_counts_every_copy() {
        let a = [vec![0, 0, 3], vec![4, 4, 4, 2, 5]];
        let s = [vec![0], vec![0, 0, 1]];
        let m = [vec![1e16], vec![1., 1., 0.5]];
        let result = reduce(&a, &s, &m, &[0, 1, 1]).unwrap();
        assert_eq!(result.geometry, [8, 8, 7, 11]);
        assert_eq!(result.faces, [5, 2]);
        assert_eq!(result.painted, [1e16, 1.]);
    }

    #[test]
    fn outside_references_and_missing_rows_cannot_create_slots() {
        let mesh = [vec![4, 4, 4]];
        assert_eq!(reduce(&mesh, &[], &[], &[]), None);
        assert_eq!(reduce(&mesh, &[vec![3]], &[vec![1.]], &[0]), None);
        assert_eq!(reduce(&mesh, &[vec![0]], &[vec![1.]], &[-1]), None);
        assert_eq!(reduce(&mesh, &[vec![0]], &[vec![1.]], &[1]), None);
        assert_eq!(
            reduce(&mesh, &[vec![0]], &[vec![1.]], &[]),
            Some(Totals::default())
        );
    }

    #[test]
    fn overflow_and_unreferenced_records() {
        let max = i64::MAX;
        let shapes = [vec![0, 0, max, 4], vec![1, 1, 3], vec![-1]];
        let slots = [vec![], vec![], vec![]];
        let areas = [vec![], vec![], vec![]];
        let ok = reduce(&shapes, &slots, &areas, &[0]).unwrap();
        assert_eq!(ok.geometry, [0, 0, 2, max]);
        assert_eq!(reduce(&shapes, &slots, &areas, &[0, 1]), None);
        let overflow = [vec![0, 0, max, 5]];
        assert_eq!(reduce(&overflow, &[vec![]], &[vec![]], &[0]), None);
        assert_eq!(reduce(&shapes, &slots, &areas, &[0, 2]), None);
    }
}
