// SPDX-License-Identifier: GPL-3.0-or-later
//! Ordered, non-rooted STEP entities for one IFC body. Geometry only:
//! owner history, project structure and persistent ids belong to the writer.
use crate::segment_faces::point_key;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use std::{collections::HashMap, fmt::Write};

fn parse_uuid(raw: &[u8]) -> PyResult<uuid::Uuid> {
    uuid::Uuid::from_slice(raw).map_err(|_| PyValueError::new_err("bytes is not a 16-char string"))
}

#[pyfunction]
pub fn ifc_compressed_guid(raw: &[u8]) -> PyResult<String> {
    Ok(crate::ifc_ids::compressed(parse_uuid(raw)?))
}

#[pyfunction]
pub fn ifc_stable_guid(namespace: &[u8], key: &str) -> PyResult<String> {
    Ok(crate::ifc_ids::stable(parse_uuid(namespace)?, key))
}

type Shapes = Vec<Vec<Vec<[f32; 3]>>>;

struct Rows {
    next: i128,
    points: HashMap<[u64; 3], i128>,
    lines: Vec<String>,
    bounds: Option<[[f64; 3]; 2]>,
}

fn number(v: f32) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else {
        format!("{v:.6}")
    }
}

impl Rows {
    fn add(&mut self, entity: &str, attributes: &str) -> i128 {
        let id = self.next;
        self.next += 1;
        self.lines.push(format!("#{id}={entity}({attributes});"));
        id
    }
    fn point(&mut self, xyz: [f32; 3]) -> i128 {
        // The quantity set needs the unrounded world-space extents. Include
        // every ring position, even near-duplicates aliased by STEP rounding.
        let p = xyz.map(f64::from);
        crate::include_position(self.bounds.get_or_insert([p; 2]), p);
        let key = point_key(xyz, 1_000_000.);
        if let Some(id) = key.and_then(|k| self.points.get(&k)) {
            return *id;
        }
        let [x, y, z] = xyz.map(number);
        let id = self.add("IFCCARTESIANPOINT", &format!("({x},{y},{z})"));
        if let Some(k) = key {
            self.points.insert(k, id);
        }
        id
    }
    fn face(&mut self, rings: Vec<Vec<[f32; 3]>>) -> i128 {
        let mut bounds = Vec::with_capacity(rings.len());
        for (i, ring) in rings.into_iter().enumerate() {
            let ids = references(ring.into_iter().map(|p| self.point(p)));
            let poly = self.add("IFCPOLYLOOP", &ids);
            let name = if i == 0 {
                "IFCFACEOUTERBOUND"
            } else {
                "IFCFACEBOUND"
            };
            bounds.push(self.add(name, &format!("#{poly},.T.")));
        }
        self.add("IFCFACE", &references(bounds.into_iter()))
    }
}

fn references(ids: impl Iterator<Item = i128>) -> String {
    let mut out = String::from("(");
    for (i, id) in ids.enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(&mut out, "#{id}");
    }
    out.push(')');
    out
}

type Body = (Vec<String>, [f64; 3]);

fn representation(shapes: Shapes, first: i64, body: i64, closed: bool) -> Body {
    let mut w = Rows {
        next: first.into(),
        points: HashMap::new(),
        lines: Vec::new(),
        bounds: None,
    };
    let members = references(shapes.into_iter().map(|s| w.face(s)));
    let (item, kind) = if closed {
        let shell = w.add("IFCCLOSEDSHELL", &members);
        (w.add("IFCFACETEDBREP", &format!("#{shell}")), "Brep")
    } else {
        let shell = w.add("IFCOPENSHELL", &members);
        (
            w.add("IFCSHELLBASEDSURFACEMODEL", &format!("(#{shell})")),
            "SurfaceModel",
        )
    };
    w.add(
        "IFCSHAPEREPRESENTATION",
        &format!("#{body},'Body','{kind}',(#{item})"),
    );
    let [low, high] = w.bounds.unwrap_or_default();
    (w.lines, std::array::from_fn(|i| high[i] - low[i]))
}

/// Inputs are QVector3D values. At six decimal places, formatting the f32
/// directly has the same ties and sign of zero as the source's round/format.
/// The point table is intentionally per representation.
#[pyfunction]
pub fn ifc_body(
    py: Python<'_>,
    shapes: Shapes,
    first: i64,
    body: i64,
    closed: bool,
) -> PyResult<Body> {
    if shapes.iter().any(|s| s.is_empty()) {
        return Err(PyValueError::new_err("expected an outer loop"));
    }
    Ok(py.detach(move || representation(shapes, first, body, closed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_aliases_preserve_first_spelling() {
        let row = vec![[-0.0, 0.0, 0.0], [0.0; 3], [0.0000005, 0.0, 0.0], [1.0; 3]];
        let (lines, spans) = representation(vec![vec![row]], 21, 2, true);
        assert_eq!(spans, [1.0; 3]);
        assert_eq!(
            lines[0],
            "#21=IFCCARTESIANPOINT((-0.000000,0.000000,0.000000));"
        );
        assert_eq!(lines[2], "#23=IFCPOLYLOOP((#21,#21,#21,#22));");
        assert_eq!(
            lines[7],
            "#28=IFCSHAPEREPRESENTATION(#2,'Body','Brep',(#27));"
        );
    }
}
