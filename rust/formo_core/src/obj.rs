// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use numpy::{PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::{exceptions::PyValueError, prelude::*};

const EOL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

#[derive(Default)]
struct Points {
    indices: HashMap<[u64; 3], usize>,
    values: Vec<[f32; 3]>,
}

impl Points {
    fn index(&mut self, point: [f32; 3], scale: f64) -> usize {
        let next = self.values.len() + 1;
        if let Some(key) = crate::segment_faces::point_key(point, scale) {
            let i = *self.indices.entry(key).or_insert(next);
            if i != next {
                return i;
            }
        }
        self.values.push(point);
        next
    }

    fn write(&self, out: &mut impl Write, tag: &str) -> io::Result<()> {
        for &point in &self.values {
            let [x, y, z] = point.map(|x| Fixed(f64::from(x)));
            write!(out, "{tag} {x} {y} {z}{EOL}")?;
        }
        Ok(())
    }
}

struct Fixed(f64);

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_nan() {
            f.write_str("nan")
        } else {
            write!(f, "{:.6}", self.0)
        }
    }
}

/// Ordered OBJ vertices and triangles, accumulated in bounded batches.
#[pyclass]
#[derive(Default)]
pub struct ObjMesh {
    points: Points,
    normals: Points,
    groups: Vec<Vec<[[usize; 3]; 3]>>,
}

#[pymethods]
impl ObjMesh {
    #[new]
    fn new() -> Self {
        Self::default()
    }

    fn add_triangles(
        &mut self,
        py: Python<'_>,
        positions: PyReadonlyArray2<'_, f32>,
        normals: PyReadonlyArray2<'_, f32>,
        texture_indices: Vec<usize>,
        materials: Vec<usize>,
    ) -> PyResult<()> {
        let n = texture_indices.len();
        if positions.shape() != [n, 3] || normals.shape() != [n, 3]
            || materials.len().checked_mul(3) != Some(n)
        {
            return Err(PyValueError::new_err("Invalid OBJ triangle arrays"));
        }
        let (p, _) = positions.as_slice()?.as_chunks::<3>();
        let (ns, _) = normals.as_slice()?.as_chunks::<3>();
        self.append(py, p, ns, &texture_indices, materials)
    }

    /// The editable mesh yields Python tuples. Accept them in bounded
    /// blocks without staging the same triples in temporary NumPy arrays.
    fn add_corners(
        &mut self,
        py: Python<'_>,
        positions: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        texture_indices: Vec<usize>,
        materials: Vec<usize>,
    ) -> PyResult<()> {
        let n = texture_indices.len();
        if positions.len() != n || normals.len() != n || materials.len().checked_mul(3) != Some(n) {
            return Err(PyValueError::new_err("Invalid OBJ triangle arrays"));
        }
        self.append(py, &positions, &normals, &texture_indices, materials)
    }

    fn write(
        &self,
        py: Python<'_>,
        path: PathBuf,
        material_file: &str,
        names: Vec<String>,
        uvs: Vec<[f64; 2]>,
    ) -> PyResult<()> {
        if self.groups.len() != names.len() {
            return Err(PyValueError::new_err("Invalid OBJ material names"));
        }
        py.detach(|| -> io::Result<()> {
            let mut out = BufWriter::with_capacity(64 << 10, File::create(path)?);
            write!(out, "# FORMO · 方墨 OBJ export{EOL}mtllib {material_file}{EOL}")?;
            self.points.write(&mut out, "v")?;
            for [u, v] in uvs {
                write!(out, "vt {} {}{EOL}", Fixed(u), Fixed(v))?;
            }
            self.normals.write(&mut out, "vn")?;
            for (name, triangles) in names.iter().zip(&self.groups) {
                write!(out, "usemtl {name}{EOL}")?;
                for triangle in triangles {
                    out.write_all(b"f")?;
                    for &[v, uv, n] in triangle {
                        if uv == 0 {
                            write!(out, " {v}//{n}")?;
                        } else {
                            write!(out, " {v}/{uv}/{n}")?;
                        }
                    }
                    out.write_all(EOL.as_bytes())?;
                }
            }
            out.flush()
        })?;
        Ok(())
    }
}

impl ObjMesh {
    fn append(
        &mut self,
        py: Python<'_>,
        p: &[[f32; 3]],
        ns: &[[f32; 3]],
        texture_indices: &[usize],
        materials: Vec<usize>,
    ) -> PyResult<()> {
        py.detach(|| -> Result<(), &'static str> {
            for (t, material) in materials.into_iter().enumerate() {
                if material == self.groups.len() {
                    self.groups.push(Vec::new());
                }
                let group = self.groups.get_mut(material).ok_or("Invalid OBJ material index")?;
                let triangle = std::array::from_fn(|i| {
                    let j = t * 3 + i;
                    [
                        self.points.index(p[j], 1_000_000.0),
                        texture_indices[j],
                        self.normals.index(ns[j], 100_000.0),
                    ]
                });
                group.push(triangle);
            }
            Ok(())
        }).map_err(PyValueError::new_err)?;
        Ok(())
    }
}
