// SPDX-License-Identifier: GPL-3.0-or-later
//! Isolated primitives. A placement and its mesh are stored separately, just
//! as in a FORMO document. Quantize only at the model's float32 storage boundary.
use super::{fail, Result};
use formo_api::Measurement;
use serde::Serialize;

pub type Point = [f64; 3];

#[derive(Clone, Debug, Serialize)]
pub struct Mesh {
    pub points: Vec<Point>,
    pub edges: Vec<[usize; 2]>,
    pub faces: Vec<Vec<usize>>,
}

pub fn coordinate(value: f64) -> Result<f64> {
    let stored = f64::from(value as f32);
    if !stored.is_finite() || stored.abs() > 1.0e9 {
        return fail(
            "range",
            "Use finite model coordinates within one billion metres.",
        );
    }
    Ok(stored)
}

pub fn point(p: Point) -> Result<Point> {
    Ok([coordinate(p[0])?, coordinate(p[1])?, coordinate(p[2])?])
}

fn length(value: f64) -> Result<f64> {
    let stored = coordinate(value)?;
    // The mesh welds vertices at 0.1 mm. A collapsed side cannot round trip.
    if stored <= 1e-4 {
        return fail("size", "Each side must exceed the 0.1 mm weld tolerance.");
    }
    Ok(stored)
}

impl Mesh {
    pub fn rectangle(x: f64, y: f64) -> Result<Self> {
        let (x, y) = (length(x)?, length(y)?);
        Ok(Self {
            points: vec![[0., 0., 0.], [x, 0., 0.], [x, y, 0.], [0., y, 0.]],
            edges: vec![[0, 1], [1, 2], [2, 3], [3, 0]],
            faces: vec![vec![0, 1, 2, 3]],
        })
    }

    pub fn extrude(&mut self, height: f64) -> Result<()> {
        if self.faces.len() != 1 || self.points.len() != 4 {
            return fail(
                "not_rectangle",
                "Extrude a rectangle created earlier in this recipe.",
            );
        }
        let height = length(height)?;
        self.faces[0].reverse();
        self.faces.push(vec![4, 5, 6, 7]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            let [x, y, _] = self.points[i];
            self.points.push([x, y, height]);
            self.edges.extend([[4 + i, 4 + j], [i, 4 + i]]);
            self.faces.push(vec![i, j, 4 + j, 4 + i]);
        }
        Ok(())
    }

    pub fn local(&self) -> Measurement {
        let mut bounds = [self.points[0]; 2];
        for p in &self.points {
            for (axis, &v) in p.iter().enumerate() {
                bounds[0][axis] = bounds[0][axis].min(v);
                bounds[1][axis] = bounds[1][axis].max(v);
            }
        }
        Measurement {
            vertices: self.points.len(),
            edges: self.edges.len(),
            faces: self.faces.len(),
            bounds,
        }
    }
}

pub fn placed(mut geometry: Measurement, translation: Point) -> Result<Measurement> {
    for (i, delta) in translation.into_iter().enumerate() {
        let [low, high] = geometry.bounds.map(|v| v[i]);
        let min = coordinate(low + delta)?;
        let max = coordinate(high + delta)?;
        if high < low || (high > low && max == min) {
            return fail(
                "precision",
                "This placement collapses a dimension at model precision.",
            );
        }
        geometry.bounds[0][i] = min;
        geometry.bounds[1][i] = max;
    }
    Ok(geometry)
}

pub fn translate(old: Point, delta: Point) -> Result<Point> {
    let next = point(std::array::from_fn(|i| old[i] + delta[i]))?;
    if (0..3).any(|i| delta[i] != 0. && old[i] == next[i]) {
        return fail(
            "precision",
            "At this location the requested movement is below model precision.",
        );
    }
    Ok(next)
}
