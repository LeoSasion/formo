// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only parts of a container in an existing native drawing.
use super::{Definition, Drawing, Result};
use crate::model::{explicit::area_vector, fail};
use indexmap::IndexMap;
use std::collections::HashMap;

type Point = [f64; 3];

pub struct Part {
    pub id: String,
    pub name: String,
    pub material: String,
    pub size: Point,
    pub hidden: bool,
}

pub struct CutLine {
    pub names: Vec<String>,
    pub material: String,
    pub size: Point,
}

pub struct PartList {
    pub name: String,
    pub rows: Vec<Part>,
    pub cut: Vec<CutLine>,
}

fn extent(points: &[Point], frame: formo_api::Frame) -> Point {
    let Some(first) = points.first() else {
        return [0.; 3];
    };
    let mut bounds = [frame.apply(*first); 2];
    for &p in &points[1..] {
        crate::include_position(&mut bounds, frame.apply(p));
    }
    std::array::from_fn(|i| bounds[1][i] - bounds[0][i])
}

// Symmetric 3x3 Jacobi rotations. The general geometry bounds fit a
// prescribed orientation. Here the sample covariance supplies the axes.
fn part_size(points: &[Point]) -> Point {
    let mut axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut best = extent(points, formo_api::Frame(axes));
    if points.len() >= 4 && best.iter().all(|&v| v > 0.) {
        let mean: Point =
            std::array::from_fn(|i| points.iter().map(|v| v[i]).sum::<f64>() / points.len() as f64);
        let mut a = [[0.; 3]; 3];
        for point in points {
            let v: Point = std::array::from_fn(|i| point[i] - mean[i]);
            for i in 0..3 {
                for j in 0..3 {
                    a[i][j] += v[i] * v[j];
                }
            }
        }
        let tolerance = (a[0][0] + a[1][1] + a[2][2]) * f64::EPSILON;
        for _ in 0..12 {
            let mut done = true;
            for (p, q) in [(0, 1), (0, 2), (1, 2)] {
                if a[p][q].abs() <= tolerance {
                    continue;
                }
                done = false;
                let (s, c) = (0.5 * (2. * a[p][q]).atan2(a[p][p] - a[q][q])).sin_cos();
                let rotate = |x: f64, y: f64| [c * x + s * y, c * y - s * x];
                for k in 0..3 {
                    [a[p][k], a[q][k]] = rotate(a[p][k], a[q][k]);
                    [axes[p][k], axes[q][k]] = rotate(axes[p][k], axes[q][k]);
                }
                for row in &mut a {
                    [row[p], row[q]] = rotate(row[p], row[q]);
                }
            }
            if done {
                break;
            }
        }
        let own = extent(points, formo_api::Frame(axes));
        if own.iter().product::<f64>() < 0.8 * best.iter().product::<f64>() {
            best = own;
        }
    }
    best.sort_by(|a, b| b.total_cmp(a));
    best
}

fn paint<'a>(def: &'a Definition<'_>) -> IndexMap<Option<&'a str>, f64> {
    let mut result = IndexMap::new();
    let attrs = def.attributes.map_or(&[][..], |a| a.faces.as_slice());
    for (face, outer) in def.wire.faces.iter().enumerate() {
        let area = |ring: &[usize]| area_vector(def.points(), ring).len() * 0.5;
        let net = area(outer) - def.wire.holes_at(face).iter().map(|r| area(r)).sum::<f64>();
        let name = attrs
            .binary_search_by_key(&face, |a| a.face)
            .ok()
            .and_then(|i| attrs[i].material.as_deref());
        *result.entry(name).or_default() += net.max(0.);
    }
    result
}

fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
        let mut out = String::new();
        while let Some(ch) = it.next_if(|c| c.is_ascii_digit()) {
            if ch != '0' || !out.is_empty() {
                out.push(ch);
            }
        }
        out
    }
    let mut a = a.chars().peekable();
    let mut b = b.chars().peekable();
    loop {
        let (Some(x), Some(y)) = (a.peek(), b.peek()) else {
            return a.peek().cmp(&b.peek());
        };
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let l = digits(&mut a);
            let r = digits(&mut b);
            l.len().cmp(&r.len()).then_with(|| l.cmp(&r))
        } else {
            a.next()
                .unwrap()
                .to_lowercase()
                .cmp(b.next().unwrap().to_lowercase())
        };
        if !order.is_eq() {
            return order;
        }
    }
}

fn cut_list(rows: &[Part]) -> Vec<CutLine> {
    let mut groups = IndexMap::new();
    for row in rows {
        let mm = row.size.map(|v| (v * 1000.).round_ties_even() as i64);
        let line = groups
            .entry((&row.material, mm, row.size[2] < 0.0005))
            .or_insert_with(|| CutLine {
                names: vec![],
                material: row.material.clone(),
                size: row.size,
            });
        line.names.push(row.name.clone());
    }
    let mut lines: Vec<_> = groups.into_values().collect();
    for line in &mut lines {
        line.names.sort_by(|a, b| natural(a, b));
    }
    let key = |line: &CutLine| line.size.map(|d| (d * 1e6).round_ties_even() as i64);
    lines.sort_by(|a, b| {
        key(b)
            .cmp(&key(a))
            .then_with(|| natural(&a.names[0], &b.names[0]))
    });
    lines
}

impl Drawing<'_> {
    /// List direct children, including hidden members. Reduce each nested
    /// subtree to a single part. Do not use clipped or triangulated faces.
    pub fn parts(&self, id: &str) -> Result<PartList> {
        let Some(start) = self.items.iter().position(|i| i.object.id == id) else {
            return fail("scope", "Select a group.");
        };
        let parent = &self.items[start];
        let frame = parent.world.frame.transposed();
        let mut rows = vec![];
        let mut paints = HashMap::new();
        let mut budget = 1_000_000usize;
        let mut at = start + 1;
        while at < self.items.len() && self.items[at].depth > parent.depth {
            let child = &self.items[at];
            let mut points = Vec::new();
            let mut areas = IndexMap::<&str, f64>::new();
            loop {
                let node = &self.items[at];
                if let Some(index) = node.definition {
                    let def = &self.definitions[index];
                    if def.points().len() > budget {
                        return fail("limit", "Too many part vertices. Choose a smaller group.");
                    }
                    budget -= def.points().len();
                    let delta: Point =
                        std::array::from_fn(|i| node.world.origin[i] - child.world.origin[i]);
                    points.extend(def.points().iter().map(|&p| {
                        let v = node.world.frame.apply(p);
                        frame.apply(std::array::from_fn(|i| v[i] + delta[i]))
                    }));
                    for (&label, &area) in paints.entry(index).or_insert_with(|| paint(def)).iter()
                    {
                        if let Some(name) = label.or(node.material) {
                            *areas.entry(name).or_default() += area;
                        }
                    }
                }
                at += 1;
                if at >= self.items.len() || self.items[at].depth <= child.depth {
                    break;
                }
            }
            let material = areas
                .into_iter()
                .rev()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map_or("", |v| v.0)
                .to_owned();
            rows.push(Part {
                id: child.object.id.clone(),
                name: child.object.name.clone(),
                material,
                size: part_size(&points),
                hidden: child.object.hidden,
            });
        }
        Ok(PartList {
            name: parent.object.name.clone(),
            cut: cut_list(&rows),
            rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts_tilted_beam_and_flat_sheet() {
        let (s, c) = 0.53_f64.sin_cos();
        let points: Vec<_> = (0..8)
            .map(|i| {
                let x = 2.4 * (i & 1) as f64;
                let y = 0.06 * ((i >> 1) & 1) as f64;
                let z = 0.045 * ((i >> 2) & 1) as f64;
                [c * x - s * z, y, s * x + c * z]
            })
            .collect();
        for (a, b) in part_size(&points).into_iter().zip([2.4, 0.06, 0.045]) {
            assert!((a - b).abs() < 1e-10, "{a} != {b}");
        }
        assert_eq!(
            part_size(&[[0.; 3], [0., 1., 0.], [2., 1., 0.], [2., 0., 0.]]),
            [2., 1., 0.]
        );
    }
    #[test]
    fn parts_round_by_mm_preserve_material_and_surface_class() {
        let row = |name: &str, material: &str, t| Part {
            id: String::new(),
            name: name.into(),
            material: material.into(),
            size: [1., 0.3, t],
            hidden: false,
        };
        let lines = cut_list(&[
            row("Side 10", "Oak", 0.0203),
            row("Side 2", "Oak", 0.02),
            row("Trim", "Ash", 0.02),
            row("Paper", "", 0.0004),
            row("Card", "", 0.0005),
        ]);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].names, ["Side 2", "Side 10"]);
    }
}
