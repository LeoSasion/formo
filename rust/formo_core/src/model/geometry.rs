// SPDX-License-Identifier: GPL-3.0-or-later
//! Isolated primitives. A placement and its mesh are stored separately, just
//! as in a FORMO document. Quantize only at the model's float32 storage boundary.
use super::{fail, Result};
use formo_api::Measurement;
use sculta_core::{math::Vec3, primitives, PolyMesh};
use serde::{Deserialize, Serialize, Serializer};
use std::{
    borrow::Cow,
    sync::{Arc, OnceLock},
};

pub type Point = [f64; 3];

/// Small immutable parametric primitives keep snapshots and history cheap.
/// The only tessellation is the one used by diagnostics and the file/host boundary.
#[derive(Clone, Debug)]
pub struct Mesh {
    size: Point,
    wire_mesh: Option<Arc<WireMesh>>,
}

/// Saved as an advisory source in the existing group extension dictionary.
/// Always compare the actual mesh before requesting analytic reconstruction.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Cylinder {
    pub radius: f64,
    pub height: f64,
    pub segments: u32,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct WireMesh {
    pub points: Vec<Point>,
    #[serde(skip)]
    pub bounds: [Point; 2],
    pub edges: Cow<'static, [[usize; 2]]>,
    pub faces: Cow<'static, [Vec<usize>]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cylinder: Option<Cylinder>,
    /// Optional rings for leading cap faces, indexed in the same point array.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<Vec<usize>>>,
    /// Derived local projection of a holed profile. Both caps share the
    /// same triangulation, reversing bottom winding during analysis.
    #[serde(skip)]
    pub pieces: Vec<[u32; 3]>,
    /// A local curve number for a rim, zero for a smooth wall joint.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub edge_roles: Vec<u8>,
}

impl Cylinder {
    pub fn tagged(self, offset: Point, scale: f64) -> meshbrep::TaggedMesh {
        use meshbrep::primitives::{frustum, Transform};
        let transform = Transform::translate(offset.map(|x| x * scale));
        frustum(
            self.height * scale,
            self.radius * scale,
            self.radius * scale,
            self.segments,
            &transform,
        )
    }

    fn wire(self) -> WireMesh {
        let n = self.segments as usize;
        let tagged = self.tagged([0.; 3], 1.);
        // meshbrep 0.4.0 emits bottom then top. Store each quad and cap
        // intact. Construction diagonals must never become editable edges.
        let points: Vec<_> = tagged
            .positions
            .into_iter()
            .map(|p| p.map(|x| f64::from(x as f32)))
            .collect();
        let bounds = WireMesh::bounds_of(&points);
        WireMesh::prism(points, bounds, (0..n).collect(), vec![], vec![], Some(self))
    }
}

impl WireMesh {
    pub(super) fn bounds_of(points: &[Point]) -> [Point; 2] {
        let mut bounds = [points[0]; 2];
        for &point in &points[1..] {
            for (i, x) in point.into_iter().enumerate() {
                bounds[0][i] = bounds[0][i].min(x);
                bounds[1][i] = bounds[1][i].max(x);
            }
        }
        bounds
    }

    pub(super) fn holes_at(&self, index: usize) -> &[Vec<usize>] {
        self.holes.get(index).map_or(&[], Vec::as_slice)
    }

    // The bottom and top rings share indices at a constant offset. Only
    // native cylinder rims have curve IDs and soft wall seams.
    fn prism(
        points: Vec<Point>,
        bounds: [Point; 2],
        outer: Vec<usize>,
        inner: Vec<Vec<usize>>,
        pieces: Vec<[u32; 3]>,
        cylinder: Option<Cylinder>,
    ) -> Self {
        let n = points.len() / 2;
        let mut faces = Vec::with_capacity(n + 2);
        let mut edges = Vec::with_capacity(n * 3);
        let mut edge_roles = Vec::with_capacity(if cylinder.is_some() { n * 3 } else { 0 });
        let bottom = |ring: &Vec<usize>| ring.iter().rev().copied().collect::<Vec<_>>();
        let top = |ring: &Vec<usize>| ring.iter().map(|i| i + n).collect::<Vec<_>>();
        faces.push(bottom(&outer));
        faces.push(top(&outer));
        for ring in std::iter::once(&outer).chain(&inner) {
            for (&i, &j) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                faces.push(vec![i, j, j + n, i + n]);
                edges.extend([[i, j], [i + n, j + n], [i, i + n]]);
                if cylinder.is_some() {
                    edge_roles.extend([1, 2, 0]);
                }
            }
        }
        let holes = if inner.is_empty() {
            Vec::new()
        } else {
            vec![
                inner.iter().map(bottom).collect(),
                inner.iter().map(top).collect(),
            ]
        };
        Self {
            points,
            bounds,
            edges: Cow::Owned(edges),
            faces: Cow::Owned(faces),
            cylinder,
            holes,
            edge_roles,
            pieces,
        }
    }
}

struct Template {
    points: Vec<Point>,
    edges: Vec<[usize; 2]>,
    faces: Vec<Vec<usize>>,
}

impl Template {
    fn from_surface(surface: PolyMesh) -> Self {
        let mut edges = vec![];
        let faces = surface
            .faces
            .iter()
            .map(|face| {
                let vertices = &face.verts;
                for (&a, &b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
                    if !edges.contains(&[b, a]) {
                        edges.push([a, b]);
                    }
                }
                vertices.to_vec()
            })
            .collect();
        Self {
            points: surface.verts.iter().map(|p| p.to_array()).collect(),
            edges,
            faces,
        }
    }
}

impl Serialize for Mesh {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.wire().serialize(serializer)
    }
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
        Ok(Self {
            size: [length(x)?, length(y)?, 0.],
            wire_mesh: None,
        })
    }

    pub fn cuboid(x: f64, y: f64, z: f64) -> Result<Self> {
        Ok(Self {
            size: [length(x)?, length(y)?, length(z)?],
            wire_mesh: None,
        })
    }

    pub fn linework(
        points: Vec<Point>,
        edges: Option<Vec<[usize; 2]>>,
        scale: f64,
    ) -> Result<Self> {
        let wire = super::linework::build(points, edges, scale)?;
        Ok(Self {
            size: [0.; 3],
            wire_mesh: Some(Arc::new(wire)),
        })
    }

    /// Procedural faces have no free edges. A wire-only group owns them all.
    pub(super) fn loose_edges(&self) -> usize {
        self.wire_mesh
            .as_ref()
            .filter(|mesh| mesh.faces.is_empty())
            .map_or(0, |mesh| mesh.edges.len())
    }

    pub fn polygon(vertices: Vec<[f64; 2]>, holes: Vec<Vec<[f64; 2]>>, scale: f64) -> Result<Self> {
        let wire = super::profile::build(vertices, holes, scale)?;
        Ok(Self {
            size: [0.; 3],
            wire_mesh: Some(Arc::new(wire)),
        })
    }

    pub fn cylinder(radius: f64, height: f64, segments: u32) -> Result<Self> {
        if !(3..=2048).contains(&segments) {
            return fail("segments", "Use 3 to 2048 sides for a cylinder.");
        }
        let radius = length(radius)?;
        let height = length(height)?;
        let c = Cylinder {
            radius,
            height,
            segments,
        };
        // Two points within one welding cell can share a vertex. Use the
        // diagonal as a conservative lower bound, including f32 rounding.
        let chord = 2. * radius * (std::f64::consts::PI / f64::from(segments)).sin();
        if chord <= 1e-4 * std::f64::consts::SQRT_2 + radius * f64::from(f32::EPSILON) * 2. {
            return fail(
                "size",
                "Use fewer segments or a larger radius to retain each rim vertex.",
            );
        }
        Ok(Self {
            size: [radius, radius, height],
            wire_mesh: Some(Arc::new(c.wire())),
        })
    }

    #[cfg(feature = "python")]
    pub(super) fn indexed_transfer(&self) -> bool {
        self.wire_mesh.as_ref().is_some_and(|wire| {
            if let Some(cylinder) = wire.cylinder {
                cylinder.segments >= 256
            } else {
                let base = if self.size[2] > 0. {
                    wire.points.len() / 2
                } else {
                    wire.points.len()
                };
                base >= 128
            }
        })
    }

    pub fn source(&self) -> Option<Cylinder> {
        self.wire_mesh.as_ref().and_then(|w| w.cylinder)
    }

    pub(super) fn is_profile(&self) -> bool {
        self.size[2] == 0. && self.loose_edges() == 0
    }

    // A canonical rectangle and a four-point polygon can encode the same
    // face. Resolve this ambiguity identically after an FM or live read.
    pub(super) fn existing_profile(&self) -> Self {
        if let Some(wire) = self.wire_mesh.as_ref() {
            if let [[0., 0., 0.], [x, 0., 0.], [u, y, 0.], [0., v, 0.]] = wire.points.as_slice() {
                if x == u && y == v && *x > 0. && *y > 0. {
                    return Self {
                        size: [*x, *y, 0.],
                        wire_mesh: None,
                    };
                }
            }
        }
        self.clone()
    }

    pub(super) fn fill_profile(&mut self) -> Result<()> {
        let Some(source) = self.wire_mesh.as_deref() else {
            return fail(
                "not_wire",
                "Choose an independent group containing only loose edges.",
            );
        };
        self.wire_mesh = Some(Arc::new(super::profile::fill(source)?));
        Ok(())
    }

    pub fn extrude(&mut self, height: f64) -> Result<()> {
        if !self.is_profile() {
            return fail(
                "not_rectangle",
                "Extrude an independent, flat rectangle or polygon.",
            );
        }
        let height = length(height)?;
        if let Some(flat) = self.wire_mesh.take() {
            let mut wire = Arc::unwrap_or_clone(flat);
            wire.points.extend_from_within(..);
            let n = wire.points.len() / 2;
            for p in &mut wire.points[n..] {
                p[2] = height;
            }
            // Extrusion only raises the top. The local XY extrema are unchanged.
            wire.bounds[1][2] = height;
            self.wire_mesh = Some(Arc::new(WireMesh::prism(
                wire.points,
                wire.bounds,
                wire.faces.into_owned().pop().expect("profile"),
                wire.holes.pop().unwrap_or_default(),
                wire.pieces,
                None,
            )));
        }
        self.size[2] = height;
        Ok(())
    }

    pub fn surface(
        &self,
        holed: &mut std::collections::HashMap<u32, super::analysis::HoledFace>,
    ) -> PolyMesh {
        if let Some(wire) = &self.wire_mesh {
            let mut mesh = PolyMesh::new();
            for p in &wire.points {
                mesh.add_vert(Vec3::from_array(*p));
            }
            for (index, face) in wire.faces.iter().enumerate() {
                let source = (index + 1) as u32;
                let inner = wire.holes_at(index);
                if inner.is_empty() {
                    mesh.add_face(face.clone(), source, None);
                } else {
                    let n = wire.points.len() / 2;
                    let closed = self.size[2] > 0.;
                    let triangles = wire.pieces.iter().map(|tri| {
                        let [a, b, c] = tri.map(|i| i as usize);
                        if !closed {
                            [a, b, c]
                        } else if index == 0 {
                            [a, c, b]
                        } else {
                            [a + n, b + n, c + n]
                        }
                    });
                    let data = super::analysis::add_holed_face(
                        &mut mesh,
                        source,
                        face.iter().copied(),
                        inner.len(),
                        triangles,
                    );
                    holed.insert(source, data);
                }
            }
            return mesh;
        }
        let [x, y, z] = self.size;
        if z > 0. {
            let mut mesh = primitives::make_box(x, y, z, 1);
            mesh.translate(Vec3::new(x * 0.5, y * 0.5, z * 0.5));
            return mesh;
        }
        let mut mesh = PolyMesh::new();
        for point in [[0., 0., 0.], [x, 0., 0.], [x, y, 0.], [0., y, 0.]] {
            mesh.add_vert(Vec3::from_array(point));
        }
        mesh.add_face(vec![0, 1, 2, 3], 1, Some("top"));
        mesh
    }

    // The incidence of each unit primitive is invariant under positive scaling.
    // Never allocate the upstream mesh per object just to emit the same indices.
    fn template(&self) -> &'static Template {
        static RECTANGLE: OnceLock<Template> = OnceLock::new();
        static CUBOID: OnceLock<Template> = OnceLock::new();
        let (cache, z) = if self.size[2] == 0. {
            (&RECTANGLE, 0.)
        } else {
            (&CUBOID, 1.)
        };
        cache.get_or_init(|| {
            Template::from_surface(
                Self {
                    size: [1., 1., z],
                    wire_mesh: None,
                }
                .surface(&mut std::collections::HashMap::new()),
            )
        })
    }

    pub(super) fn wire(&self) -> Cow<'_, WireMesh> {
        if let Some(wire) = &self.wire_mesh {
            return Cow::Borrowed(wire);
        }
        let t = self.template();
        Cow::Owned(WireMesh {
            bounds: [[0.; 3], self.size],
            points: t
                .points
                .iter()
                .map(|p| std::array::from_fn(|i| p[i] * self.size[i]))
                .collect(),
            edges: Cow::Borrowed(&t.edges),
            faces: Cow::Borrowed(&t.faces),
            cylinder: None,
            edge_roles: Vec::new(),
            holes: Vec::new(),
            pieces: Vec::new(),
        })
    }

    pub fn local(&self) -> Measurement {
        if let Some(w) = &self.wire_mesh {
            return Measurement {
                vertices: w.points.len(),
                edges: w.edges.len(),
                faces: w.faces.len(),
                bounds: w.bounds,
            };
        }
        let t = self.template();
        Measurement {
            vertices: t.points.len(),
            edges: t.edges.len(),
            faces: t.faces.len(),
            bounds: [[0.; 3], self.size],
        }
    }
}

/// Proper signed permutations keep snapped axes exact, including at large
/// coordinates. Never approximate a general matrix as a supported placement.
pub(super) fn orient([x, y, z]: Point, degrees: u16) -> Point {
    match degrees {
        90 => [-y, x, z],
        180 => [-x, -y, z],
        270 => [y, -x, z],
        _ => [x, y, z],
    }
}

/// A supported placement applies F (negate local Y) when reflected,
/// then R (turn about world Z). The local +X ray always gives the heading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Orientation {
    pub degrees: u16,
    pub mirrored: bool,
}

impl From<&formo_api::Object> for Orientation {
    fn from(item: &formo_api::Object) -> Self {
        Self {
            degrees: item.rotation_z,
            mirrored: item.mirrored,
        }
    }
}

impl Orientation {
    pub fn apply(self, [x, y, z]: Point) -> Point {
        orient([x, if self.mirrored { -y } else { y }, z], self.degrees)
    }

    /// The 2D block of the column-major FM / Qt matrix.
    pub fn columns(self) -> [i8; 4] {
        let [c, s, _] = orient([1., 0., 0.], self.degrees).map(|v| v as i8);
        if self.mirrored {
            [c, s, s, -c]
        } else {
            [c, s, -s, c]
        }
    }

    pub fn read(m: &[f64; 16]) -> Option<Self> {
        if m[2..4] != [0., 0.] || m[6..12] != [0., 0., 0., 0., 1., 0.] || m[15] != 1. {
            return None;
        }
        let mirrored = m[4] == m[1] && m[5] == -m[0];
        if !mirrored && (m[4] != -m[1] || m[5] != m[0]) {
            return None;
        }
        let degrees = [0, 90, 180, 270]
            .into_iter()
            .find(|&a| orient([1., 0., 0.], a) == [m[0], m[1], 0.])?;
        Some(Self { degrees, mirrored })
    }

    /// Compose a world-space reflection with the existing placement.
    pub fn reflected(self, axis: formo_api::MirrorAxis) -> Self {
        let turn = match axis {
            formo_api::MirrorAxis::X => 180,
            formo_api::MirrorAxis::Y => 0,
        };
        Self {
            degrees: (360 + turn - self.degrees) % 360,
            mirrored: !self.mirrored,
        }
    }

    /// Transform an already projected definition to another placement.
    /// F R(a) = R(-a) F, so heading differences alone are insufficient.
    pub fn relative_to(self, from: Self) -> Self {
        let mirrored = self.mirrored != from.mirrored;
        let degrees = if mirrored {
            self.degrees + from.degrees
        } else {
            360 + self.degrees - from.degrees
        };
        Self {
            degrees: degrees % 360,
            mirrored,
        }
    }
}

pub(super) fn pivoted(old: Point, degrees: u16, pivot: [f64; 2]) -> Result<Point> {
    let [x, y, _] = point([pivot[0], pivot[1], 0.])?;
    let rel = [old[0] - x, old[1] - y, 0.];
    let rotated = orient(rel, degrees);
    translate(old, [rotated[0] - rel[0], rotated[1] - rel[1], 0.])
}

pub(super) fn placed(
    mut geometry: Measurement,
    translation: Point,
    orientation: Orientation,
) -> Result<Measurement> {
    if orientation != Orientation::default() {
        let [lo, hi] = geometry.bounds;
        if (0..3).any(|axis| lo[axis] > hi[axis]) {
            return fail("precision", "Invalid placement bounds.");
        }
        let [mut min, mut max] = geometry.bounds.map(|p| orientation.apply(p));
        // For a signed permutation the two opposite corners are still
        // extrema even for a non-rectangular leaf.
        for i in 0..2 {
            if min[i] > max[i] {
                std::mem::swap(&mut min[i], &mut max[i]);
            }
        }
        geometry.bounds = [min, max];
    }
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
