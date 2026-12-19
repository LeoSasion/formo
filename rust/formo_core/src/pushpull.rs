// SPDX-License-Identifier: GPL-3.0-or-later
//! Geometry queries shared by Workbench push/pull commits.

use crate::facegeom::V3;
use crate::instances::PlaceBvh;
use numpy::{PyReadonlyArray1, PyReadonlyArray2, PyUntypedArrayMethods};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

type Point = [f64; 3];

/// Immutable vertex snapshot for a single call to refine_loop_with_points.
/// Keep duplicate coordinates and row order. Equal projections on an edge
/// keep this order when the host inserts their independent vector copies.
#[pyclass(frozen)]
pub(crate) struct RimPoints {
    points: Vec<Point>,
    tree: Option<PlaceBvh>,
}

impl RimPoints {
    fn from_points(points: Vec<Point>, questions: usize) -> Self {
        let tree = (questions >= 16 && points.len() >= 64 && points.len() <= u32::MAX as usize)
            .then(|| PlaceBvh::from_boxes(points.iter().enumerate().map(|(i, &p)| (i, p, p))));
        Self { points, tree }
    }
}

#[pymethods]
impl RimPoints {
    #[new]
    fn new(py: Python<'_>, rows: PyReadonlyArray2<'_, f64>, questions: usize) -> PyResult<Self> {
        if rows.shape()[1] != 3 || !rows.is_aligned() {
            return Err(PyValueError::new_err("expected aligned 3D rim points"));
        }
        let points = crate::rows3(&rows.as_array());
        Ok(py.detach(|| Self::from_points(points, questions)))
    }

    /// Inclusive bounds, including comparisons with non-finite coordinates.
    fn inside(&self, lo: Point, hi: Point) -> Vec<usize> {
        let overlaps = |a: Point, b: Point| (0..3).all(|k| b[k] >= lo[k] && a[k] <= hi[k]);
        if let Some(tree) = &self.tree {
            let mut hits = Vec::new();
            tree.visit(overlaps, |i| {
                let p = self.points[i];
                if overlaps(p, p) {
                    hits.push(i);
                }
                true
            });
            hits.sort_unstable();
            hits
        } else {
            self.points
                .iter()
                .enumerate()
                .filter_map(|(i, &p)| overlaps(p, p).then_some(i))
                .collect()
        }
    }
}

struct FaceBox {
    lo: Point,
    hi: Point,
    empty: bool,
}

/// The original, already padded face boxes for one unchanged selection.
/// A small rim scans them directly. A long rim can reuse a hierarchy.
#[pyclass(frozen)]
pub(crate) struct PushEdgeBoxes {
    boxes: Vec<FaceBox>,
    tree: Option<PlaceBvh>,
}

impl PushEdgeBoxes {
    /// Reuse the same endpoint index for an ordered set of padded segments.
    pub(crate) fn from_bounds(
        bounds: impl IntoIterator<Item = (Point, Point, bool)>,
        questions: usize,
    ) -> Self {
        let boxes: Vec<_> = bounds
            .into_iter()
            .map(|(lo, hi, empty)| FaceBox { lo, hi, empty })
            .collect();
        let tree =
            (questions >= 16 && boxes.len() >= 64 && boxes.len() <= u32::MAX as usize).then(|| {
                PlaceBvh::from_boxes(boxes.iter().enumerate().map(|(i, row)| {
                    // Non-finite bounds are always visited. Empty faces
                    // participate even when the segment has NaN coordinates.
                    (i, if row.empty { [f64::NAN; 3] } else { row.lo }, row.hi)
                }))
            });
        Self { boxes, tree }
    }
}

#[pymethods]
impl PushEdgeBoxes {
    #[new]
    fn new(
        py: Python<'_>,
        lo: PyReadonlyArray2<'_, f64>,
        hi: PyReadonlyArray2<'_, f64>,
        bare: PyReadonlyArray1<'_, u8>,
        questions: usize,
    ) -> PyResult<Self> {
        if lo.shape() != [bare.shape()[0], 3]
            || hi.shape() != lo.shape()
            || bare.shape()[0] > u32::MAX as usize
            || !lo.is_c_contiguous()
            || !hi.is_c_contiguous()
            || !lo.is_aligned()
            || !hi.is_aligned()
        {
            return Err(PyValueError::new_err("expected matching push face boxes"));
        }
        let lo = lo.as_slice()?.as_chunks::<3>().0;
        let hi = hi.as_slice()?.as_chunks::<3>().0;
        let bare = bare.as_slice()?;
        Ok(py.detach(|| {
            Self::from_bounds(
                bare.iter()
                    .enumerate()
                    .map(|(i, &b)| (lo[i], hi[i], b != 0)),
                questions,
            )
        }))
    }

    /// Both endpoints must be inside. Return face order, never tree order.
    pub(crate) fn hits(&self, a: Point, b: Point) -> Vec<usize> {
        let inside = |lo: Point, hi: Point| {
            (0..3).all(|i| lo[i] <= a[i] && a[i] <= hi[i] && lo[i] <= b[i] && b[i] <= hi[i])
        };
        let matches = |row: &FaceBox| row.empty || inside(row.lo, row.hi);
        if let Some(tree) = &self.tree {
            let mut near = Vec::new();
            tree.visit(inside, |i| {
                if matches(&self.boxes[i]) {
                    near.push(i);
                }
                true
            });
            near.sort_unstable();
            near
        } else {
            self.boxes
                .iter()
                .enumerate()
                .filter_map(|(i, row)| matches(row).then_some(i))
                .collect()
        }
    }
}

fn vector([x, y, z]: [f32; 3]) -> V3 {
    V3(x, y, z)
}

/// Möller–Trumbore in the same order as the editable mesh. Compute each
/// triangle's determinant once for the whole batch of parallel rays.
/// Scalar comparisons and division use doubles, vector products use f32.
fn lateral<E>(
    origins: &[[f32; 3]],
    d: V3,
    triangles: &[[[f32; 3]; 3]],
    dot: impl Fn(V3, V3) -> Result<f64, E>,
    cross: impl Fn(V3, V3) -> Result<V3, E>,
) -> Result<Option<f64>, E> {
    const EPS: f64 = 1e-7;
    let mut nearest: Option<f64> = None;
    for &tri in triangles {
        let [a, b, c] = tri.map(vector);
        let e1 = b.sub(a);
        let e2 = c.sub(a);
        let p = cross(d, e2)?;
        let det = dot(e1, p)?;
        if det.abs() < EPS {
            continue;
        }
        let inv = 1. / det;
        for &origin in origins {
            let tvec = vector(origin).sub(a);
            let u = dot(tvec, p)? * inv;
            // Preserve unordered comparisons if a dot product overflowed.
            #[allow(clippy::manual_range_contains)]
            if u < -EPS || u > 1. + EPS {
                continue;
            }
            let q = cross(tvec, e1)?;
            let v = dot(d, q)? * inv;
            if v < -EPS || u + v > 1. + EPS {
                continue;
            }
            let t = dot(e2, q)? * inv;
            if t > 1e-4 && nearest.is_none_or(|x| t < x) {
                nearest = Some(t);
            }
        }
    }
    // Stop a millimetre short of a lateral graze.
    Ok(nearest.map(|t| (t - 1e-3).max(0.)))
}

#[pyfunction]
#[pyo3(signature=(samples,direction,triangles,hypot,*,qt_vector=None))]
pub(crate) fn push_lateral_limit(
    py: Python<'_>,
    samples: Vec<[f32; 3]>,
    direction: [f32; 3],
    triangles: Vec<[[f32; 3]; 3]>,
    hypot: Option<&str>,
    qt_vector: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<f64>> {
    let direction = vector(direction);
    if let Some(name) = hypot {
        let h = crate::hypot_of(name)?;
        return py.detach(|| {
            lateral(
                &samples,
                direction,
                &triangles,
                |a, b| Ok(f64::from(a.dot(b, h))),
                |a, b| Ok(a.cross(b, h)),
            )
        });
    }
    // On an uncalibrated Qt build use the host only for its primitives,
    // with the same triangle traversal and scalar comparisons above.
    let ty = qt_vector.ok_or_else(|| PyValueError::new_err("Expected Qt vector arithmetic"))?;
    let point = |v: V3| ty.call1((v.0, v.1, v.2));
    let dot = ty.getattr("dotProduct")?;
    let cross = ty.getattr("crossProduct")?;
    lateral(
        &samples,
        direction,
        &triangles,
        |a, b| dot.call1((point(a)?, point(b)?))?.extract(),
        |a, b| {
            Ok(vector(
                cross
                    .call1((point(a)?, point(b)?))?
                    .call_method0("toTuple")?
                    .extract()?,
            ))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{lateral, vector};
    use crate::facegeom::Hypot;

    #[test]
    fn closed_boxes_keep_nonfinite_and_duplicate_point_order() {
        let mut points = vec![[2., 3., 4.]; 80];
        points[0] = [f64::INFINITY; 3];
        points[17] = [f64::NAN; 3];
        points[3] = [-1., -0., 0.];
        points[75] = [1., 0., 0.];
        points[79] = points[3];
        for n in [4, 80] {
            let index = super::RimPoints::from_points(points.clone(), n);
            assert_eq!(index.inside([-1., 0., 0.], [1., 0., 0.]), vec![3, 75, 79]);
            assert!(index.inside([f64::NAN; 3], [1.; 3]).is_empty());
            assert_eq!(index.inside([2.; 3], [f64::INFINITY; 3]).len(), 76);
            assert_eq!(
                index.inside([f64::INFINITY; 3], [f64::INFINITY; 3]),
                vec![0]
            );
        }
    }

    #[test]
    fn lateral_does_not_clamp_parallel_or_near_contacts() {
        let d = vector([0., 0., 1.]);
        let h = Hypot::Msvc;
        let tri = |z| [[0., 0., z], [1., 0., z], [0., 1., z]];
        let vertical = [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.]];
        let run = |x, rows: &[[[f32; 3]; 3]]| {
            lateral(
                &[[x, 0., 0.]],
                d,
                rows,
                |a, b| Ok::<_, std::convert::Infallible>(f64::from(a.dot(b, h))),
                |a, b| Ok(a.cross(b, h)),
            )
        };
        assert!(matches!(run(0., &[tri(0.0001), vertical]), Ok(None)));
        assert!(matches!(run(1., &[tri(0.0005)]), Ok(Some(0.))));
        assert!(matches!(run(0., &[tri(2.), tri(1.)]), Ok(Some(x)) if x == 0.999));
        assert!(matches!(run(-0.01, &[tri(1.)]), Ok(None)));
    }
}
