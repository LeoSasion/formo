// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Marco Sumari Tellez and IngeTrazo contributors.

use crate::gltf::uv_key;
use pyo3::types::{PyDict, PyFloat, PyList, PyTuple};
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

#[derive(Default)]
struct TextureIndex {
    seen: HashMap<[u64; 2], usize>,
    values: Vec<[f64; 2]>,
}

impl TextureIndex {
    fn index(&mut self, pair: [f64; 2]) -> usize {
        if pair.iter().any(|x| x.is_nan()) {
            // round(nan, 6) produces a new, unequal key on every read.
            self.values.push(pair);
            return self.values.len();
        }
        *self.seen.entry(pair.map(uv_key)).or_insert_with(|| {
            self.values.push(pair);
            self.values.len()
        })
    }
}

/// If a provider supplies a Python number, preserve its __round__, hash
/// and equality, even against the coordinates already indexed as floats.
struct LiveUvs {
    index: Py<PyDict>,
    pairs: Py<PyList>,
}

impl LiveUvs {
    fn add(&self, pair: &Bound<'_, PyAny>) -> PyResult<usize> {
        let py = pair.py();
        let index = self.index.bind(py);
        let pairs = self.pairs.bind(py);
        let round = py.import("builtins")?.getattr("round")?;
        let key = (
            round.call1((pair.get_item(0)?, 6))?,
            round.call1((pair.get_item(1)?, 6))?,
        )
            .into_pyobject(py)?;
        if let Some(id) = index.get_item(&key)? {
            return id.extract();
        }
        pairs.append((pair.get_item(0)?, pair.get_item(1)?))?;
        let id = pairs.len();
        index.set_item(key, id)?;
        Ok(id)
    }

    fn from_index(py: Python<'_>, existing: &TextureIndex) -> PyResult<Self> {
        let table = Self {
            index: PyDict::new(py).unbind(),
            pairs: PyList::empty(py).unbind(),
        };
        for &[u, v] in &existing.values {
            table.add((u, v).into_pyobject(py)?.as_any())?;
        }
        Ok(table)
    }
}

/// Ordered OBJ vertices and triangles, accumulated in bounded batches.
#[pyclass]
#[derive(Default)]
pub struct ObjMesh {
    points: Points,
    normals: Points,
    groups: Vec<Vec<[[usize; 3]; 3]>>,
    textures: TextureIndex,
    live_uvs: Option<LiveUvs>,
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
        if positions.shape() != [n, 3]
            || normals.shape() != [n, 3]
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

    /// Keep ordinary coordinates inside the core from projection through
    /// first use. If prior keys can execute Python, index each live value
    /// later, in the same order as its vertex and normal reads.
    #[pyo3(signature=(triangles, vector, *, planar=None, affine=None))]
    fn projected_indices(
        &mut self,
        triangles: &Bound<'_, PyList>,
        vector: &Bound<'_, pyo3::types::PyType>,
        planar: Option<crate::texture::PlanarTile>,
        affine: Option<[f64; 8]>,
    ) -> PyResult<Option<Vec<[usize; 3]>>> {
        if self.live_uvs.is_some() {
            return Ok(None);
        }
        let rows = crate::texture::texture_export_uvs(triangles, vector, planar, affine)?;
        Ok(rows.map(|rows| {
            rows.into_iter()
                .map(|tri| tri.map(|(u, v)| self.textures.index([u, v])))
                .collect()
        }))
    }

    /// Project and store one ordinary flat face in triangle order.
    /// Validate the entire stream before adding the first vertex or UV.
    #[pyo3(signature=(triangles, vector, normal, material, *, planar=None, affine=None))]
    fn add_projected(
        &mut self,
        triangles: &Bound<'_, PyList>,
        vector: &Bound<'_, pyo3::types::PyType>,
        normal: [f32; 3],
        material: usize,
        planar: Option<crate::texture::PlanarTile>,
        affine: Option<[f64; 8]>,
    ) -> PyResult<bool> {
        if self.live_uvs.is_some() {
            return Ok(false);
        }
        if material > self.groups.len() {
            return Err(PyValueError::new_err("Invalid OBJ material index"));
        }
        let Some(rows) =
            crate::texture::project_triangles(triangles, vector, planar, affine, |p, uv| (p, uv))?
        else {
            return Ok(false);
        };
        for row in rows {
            let corners = row.map(|(p, (u, v))| (p, self.textures.index([u, v]), normal));
            self.push_triangle(material, corners)
                .map_err(PyValueError::new_err)?;
        }
        Ok(true)
    }

    /// A host-supplied projection can have variable length, unusual
    /// numeric types or observable indexed reads. Visit one pair at a time.
    fn uv_index(&mut self, pair: &Bound<'_, PyAny>) -> PyResult<usize> {
        if let Some(live) = &self.live_uvs {
            return live.add(pair);
        }
        if let Ok(pair) = pair.cast_exact::<PyTuple>() {
            if pair.len() == 2 {
                let (u, v) = (pair.get_item(0)?, pair.get_item(1)?);
                if let (Ok(u), Ok(v)) = (u.cast_exact::<PyFloat>(), v.cast_exact::<PyFloat>()) {
                    return Ok(self.textures.index([u.value(), v.value()]));
                }
            }
        }
        let live = LiveUvs::from_index(pair.py(), &self.textures)?;
        let id = live.add(pair)?;
        self.textures = TextureIndex::default();
        self.live_uvs = Some(live);
        Ok(id)
    }

    fn write(
        &self,
        py: Python<'_>,
        path: PathBuf,
        material_file: &str,
        names: Vec<String>,
        uvs: Vec<[f64; 2]>,
    ) -> PyResult<()> {
        self.write_rows(py, path, material_file, names, &uvs)
    }

    fn write_indexed(
        &self,
        py: Python<'_>,
        path: PathBuf,
        material_file: &str,
        names: Vec<String>,
    ) -> PyResult<()> {
        let values: Vec<[f64; 2]>;
        let uvs = if let Some(live) = &self.live_uvs {
            values = live.pairs.bind(py).extract()?;
            &values
        } else {
            &self.textures.values
        };
        self.write_rows(py, path, material_file, names, uvs)
    }
}

impl ObjMesh {
    fn write_rows(
        &self,
        py: Python<'_>,
        path: PathBuf,
        material_file: &str,
        names: Vec<String>,
        uvs: &[[f64; 2]],
    ) -> PyResult<()> {
        if self.groups.len() != names.len() {
            return Err(PyValueError::new_err("Invalid OBJ material names"));
        }
        py.detach(|| -> io::Result<()> {
            let mut out = BufWriter::with_capacity(64 << 10, File::create(path)?);
            write!(
                out,
                "# FORMO · 方墨 OBJ export{EOL}mtllib {material_file}{EOL}"
            )?;
            self.points.write(&mut out, "v")?;
            for &[u, v] in uvs {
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

    fn push_triangle(
        &mut self,
        material: usize,
        corners: [([f32; 3], usize, [f32; 3]); 3],
    ) -> Result<(), &'static str> {
        if material == self.groups.len() {
            self.groups.push(Vec::new());
        }
        let group = self
            .groups
            .get_mut(material)
            .ok_or("Invalid OBJ material index")?;
        group.push(corners.map(|(point, tex, normal)| {
            [
                self.points.index(point, 1_000_000.0),
                tex,
                self.normals.index(normal, 100_000.0),
            ]
        }));
        Ok(())
    }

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
                let corners = std::array::from_fn(|i| {
                    let j = t * 3 + i;
                    (p[j], texture_indices[j], ns[j])
                });
                self.push_triangle(material, corners)?;
            }
            Ok(())
        })
        .map_err(PyValueError::new_err)?;
        Ok(())
    }
}
